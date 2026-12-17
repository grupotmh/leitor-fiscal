Leitor de QR Code WeChat (OpenCV), de `qr-scanner-wechat` 0.1.3 (MIT, Anthony Fu),
com OpenCV e modelos WeChat QRCode (Apache 2.0).

Alteração: em `wasm.js`, a função do embind que nomeava funções com
`new Function(...)` foi trocada por uma equivalente sem `new Function`.
Ele roda em `worker.js`, que tem política de segurança própria no `netlify.toml`.
