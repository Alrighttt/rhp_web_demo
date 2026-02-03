import init, { connect } from "../rust/pkg/wt_demo.js";

const logEl = document.getElementById("log");
const urlEl = document.getElementById("url");
const btn = document.getElementById("btn");

function log(s) {
    logEl.textContent += s + "\n";
    console.log(s);
}

btn.addEventListener("click", async () => {
    try {
        log("Loading wasm...");
        await init();
        log("WASM loaded. Connecting...");
        await connect(urlEl.value);
        log("connect() returned (connection established; listener running).");
    } catch (e) {
        log("Error: " + (e?.stack || e));
    }
});