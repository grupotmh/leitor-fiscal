// Leitor de QR WeChat (OpenCV) num Worker separado. O OpenCV gera parte do seu
// código em tempo de execução, o que a política de segurança da página não
// permite; o Worker tem a própria política (netlify.toml) e a página continua
// sem 'unsafe-eval'.
let pronto = null;
async function iniciar() {
  const m = await import("./wasm.js");
  // "cv" é um objeto "thenable": o await entrega o módulo do OpenCV já pronto.
  const cv = await m.cv;
  if (cv.ready) await cv.ready;
  cv.FS_createDataFile("/", "detect.prototxt", m.detect_prototxt, true, false, false);
  cv.FS_createDataFile("/", "detect.caffemodel", m.detect_caffemodel, true, false, false);
  cv.FS_createDataFile("/", "sr.prototxt", m.sr_prototxt, true, false, false);
  cv.FS_createDataFile("/", "sr.caffemodel", m.sr_caffemodel, true, false, false);
  const det = new cv.wechat_qrcode_WeChatQRCode("detect.prototxt", "detect.caffemodel", "sr.prototxt", "sr.caffemodel");
  return { cv, det };
}
self.onmessage = async (e) => {
  const { id, data, width, height } = e.data;
  try {
    const { cv, det } = await (pronto ??= iniciar());
    const rgba = cv.imread({ data: new Uint8ClampedArray(data.buffer ?? data), width, height });
    const pontos = new cv.MatVector();
    const res = det.detectAndDecode(rgba, pontos);
    const textos = [];
    for (let i = 0; i < res.size(); i++) textos.push(res.get(i));
    rgba.delete(); pontos.delete(); res.delete?.();
    self.postMessage({ id, textos });
  } catch (err) {
    self.postMessage({ id, erro: String(err?.message || err) });
  }
};
