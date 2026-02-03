use bytes::Bytes;
use js_sys::{Reflect, Uint8Array};
use sia::encoding::Error as EncodingError;
use sia::encoding_async::{AsyncDecoder, AsyncEncoder};
use sia::rhp::{Error as RhpError, RPCRequest, RPCResponse, RPCSettings, Transport};
use std::future::Future;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    console, ReadableStream, ReadableStreamDefaultReader, WebTransport,
    WebTransportBidirectionalStream, WritableStream, WritableStreamDefaultWriter,
};

fn format_storage(sectors: u64) -> String {
    let bytes = sectors * 4 * 1024 * 1024; // 4 MiB per sector
    if bytes >= 1_000_000_000_000 {
        format!("{:.2} TB", bytes as f64 / 1_000_000_000_000.0)
    } else if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
    } else {
        format!("{:.2} MB", bytes as f64 / 1_000_000.0)
    }
}

/// Error type for WebTransport operations
#[derive(Debug)]
pub enum WtError {
    Js(String),
    Rhp(RhpError),
    Encoding(EncodingError),
}

impl std::fmt::Display for WtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WtError::Js(s) => write!(f, "JS error: {s}"),
            WtError::Rhp(e) => write!(f, "RHP error: {e}"),
            WtError::Encoding(e) => write!(f, "Encoding error: {e}"),
        }
    }
}

impl std::error::Error for WtError {}

impl From<RhpError> for WtError {
    fn from(e: RhpError) -> Self {
        WtError::Rhp(e)
    }
}

impl From<EncodingError> for WtError {
    fn from(e: EncodingError) -> Self {
        WtError::Encoding(e)
    }
}

impl From<JsValue> for WtError {
    fn from(e: JsValue) -> Self {
        WtError::Js(format!("{e:?}"))
    }
}

impl From<WtError> for JsValue {
    fn from(e: WtError) -> Self {
        JsValue::from_str(&e.to_string())
    }
}

/// Wraps WebTransport WritableStream for encoding
pub struct WtWriter {
    writer: WritableStreamDefaultWriter,
}

impl WtWriter {
    pub fn new(writable: WritableStream) -> Result<Self, JsValue> {
        let writer = writable.get_writer()?;
        Ok(Self { writer })
    }

    pub async fn write_all(&mut self, buf: &[u8]) -> Result<(), WtError> {
        let bytes = Uint8Array::from(buf);
        JsFuture::from(self.writer.write_with_chunk(&bytes))
            .await
            .map_err(WtError::from)?;
        Ok(())
    }
}

impl AsyncEncoder for WtWriter {
    type Error = WtError;

    fn encode_buf(&mut self, buf: &[u8]) -> impl Future<Output = Result<(), Self::Error>> {
        let bytes = Uint8Array::from(buf);
        let promise = self.writer.write_with_chunk(&bytes);
        async move {
            JsFuture::from(promise).await.map_err(WtError::from)?;
            Ok(())
        }
    }
}

/// Wraps WebTransport ReadableStream for decoding
pub struct WtReader {
    reader: ReadableStreamDefaultReader,
    buffer: Vec<u8>,
    pos: usize,
}

impl WtReader {
    pub fn new(readable: ReadableStream) -> Result<Self, JsValue> {
        let reader = readable.get_reader().dyn_into()?;
        Ok(Self {
            reader,
            buffer: Vec::new(),
            pos: 0,
        })
    }

    async fn fill_buffer(&mut self, needed: usize) -> Result<(), WtError> {
        while self.buffer.len() - self.pos < needed {
            let result = JsFuture::from(self.reader.read()).await?;

            let done = Reflect::get(&result, &JsValue::from_str("done"))
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            if done {
                return Err(WtError::Js("Stream ended unexpectedly".into()));
            }

            let value = Reflect::get(&result, &JsValue::from_str("value"))?;
            let arr = Uint8Array::new(&value);
            let mut chunk = vec![0u8; arr.length() as usize];
            arr.copy_to(&mut chunk);
            self.buffer.extend(chunk);
        }
        Ok(())
    }
}

impl AsyncDecoder for WtReader {
    type Error = WtError;

    fn decode_buf(&mut self, buf: &mut [u8]) -> impl Future<Output = Result<(), Self::Error>> {
        let len = buf.len();
        let buf_ptr = buf.as_mut_ptr();
        async move {
            self.fill_buffer(len).await?;
            // SAFETY: buf_ptr is valid for len bytes and fill_buffer ensures we have enough data
            unsafe {
                std::ptr::copy_nonoverlapping(self.buffer[self.pos..].as_ptr(), buf_ptr, len);
            }
            self.pos += len;

            // Compact buffer periodically
            if self.pos > 4096 {
                self.buffer.drain(..self.pos);
                self.pos = 0;
            }
            Ok(())
        }
    }
}

/// WebTransport-based Transport implementation for Sia RHP
pub struct WtTransport {
    writer: WtWriter,
    reader: WtReader,
}

impl WtTransport {
    pub fn new(stream: WebTransportBidirectionalStream) -> Result<Self, JsValue> {
        // WebTransportSendStream/ReceiveStream inherit from WritableStream/ReadableStream
        let writer = WtWriter::new(stream.writable().into())?;
        let reader = WtReader::new(stream.readable().into())?;
        Ok(Self { writer, reader })
    }
}

impl Transport for WtTransport {
    type Error = WtError;

    fn write_request<R: RPCRequest>(
        &mut self,
        request: &R,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        async move {
            request.encode_request(&mut self.writer).await?;
            Ok(())
        }
    }

    fn write_bytes(&mut self, data: Bytes) -> impl Future<Output = Result<(), Self::Error>> {
        async move {
            self.writer.write_all(&data).await?;
            Ok(())
        }
    }

    fn write_response<R: RPCResponse>(
        &mut self,
        response: &R,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        async move {
            response.encode_response(&mut self.writer).await?;
            Ok(())
        }
    }

    fn read_response<R: RPCResponse>(&mut self) -> impl Future<Output = Result<R, Self::Error>> {
        async move { R::decode_response(&mut self.reader).await }
    }
}

#[wasm_bindgen]
pub async fn get_settings(url: String) -> Result<String, JsValue> {
    console::log_1(&format!("Connecting to {url}").into());

    let transport = WebTransport::new(&url)?;
    JsFuture::from(transport.ready()).await?;
    console::log_1(&"Connected!".into());

    let stream_js = JsFuture::from(transport.create_bidirectional_stream()).await?;
    let stream: WebTransportBidirectionalStream = stream_js.dyn_into()?;
    console::log_1(&"Stream opened".into());

    let wt_transport = WtTransport::new(stream)?;
    console::log_1(&"Requesting host settings...".into());

    let result = RPCSettings::send_request(wt_transport)
        .await?
        .complete()
        .await?;

    let settings = result.settings;

    let output = format!(
        "Host Settings\n\
         =============\n\
         Protocol Version: {}.{}.{}\n\
         Release: {}\n\
         Wallet Address: {}\n\
         Accepting Contracts: {}\n\
         Max Collateral: {} H\n\
         Max Contract Duration: {} blocks\n\
         Remaining Storage: {}\n\
         Total Storage: {}\n\
         \n\
         Prices\n\
         ------\n\
         Contract Price: {} H\n\
         Collateral: {} H/TB/block\n\
         Storage Price: {} H/TB/block\n\
         Ingress Price: {} H/TB\n\
         Egress Price: {} H/TB\n\
         Tip Height: {}\n\
         Valid Until: {}",
        settings.protocol_version[0],
        settings.protocol_version[1],
        settings.protocol_version[2],
        settings.release,
        settings.wallet_address,
        settings.accepting_contracts,
        settings.max_collateral,
        settings.max_contract_duration,
        format_storage(settings.remaining_storage),
        format_storage(settings.total_storage),
        settings.prices.contract_price,
        settings.prices.collateral,
        settings.prices.storage_price,
        settings.prices.ingress_price,
        settings.prices.egress_price,
        settings.prices.tip_height,
        settings.prices.valid_until,
    );

    Ok(output)
}
