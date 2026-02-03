# Demo

This is simplest possible demonstration of using the RHP protocol from Rust WASM.

## Build

`wasm-pack build --target web --out-dir web/pkg`

## Host

`python3 -m http.server -d web 8080`

Now connect to `http://127.0.0.1:8080` and it will prompt you to input a host URL.

This might look like: 

`https://somehost.sia.host/sia/rhp/v4`

It will output the host's settings:
```
WASM loaded
Connecting to https://somehost.sia.host:9984/sia/rhp/v4...
Settings received!
Host Settings
=============
Protocol Version: 5.0.2
Release: hostd 
Wallet Address: aca08f250ab257fd9a2b2a960c00f73d31c822d7ba2d313d1b06f6b753e99b4bcbb3e14aecf0
Accepting Contracts: true
Max Collateral: 1000000000000000000000000000 H
Max Contract Duration: 25920 blocks
Remaining Storage: 10.00 GB
Total Storage: 10.00 GB

Prices
------
Contract Price: 200000000000000000000000 H
Collateral: 63159354166 H/TB/block
Storage Price: 31579677083 H/TB/block
Ingress Price: 9094947000000 H/TB
Egress Price: 454747351000000 H/TB
Tip Height: 24862
Valid Until: 2026-02-03 17:31:57 UTC
```