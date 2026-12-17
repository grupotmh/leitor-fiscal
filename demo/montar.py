"""Monta demo-leitor-fiscal.html: um arquivo só, com o WebAssembly embutido."""
import base64, pathlib, re
raiz = pathlib.Path(__file__).resolve().parent.parent
t = (raiz / "demo/template.html").read_text()
glue = (raiz / "web/pkg/fiscal_wasm.js").read_text()
app = (raiz / "demo/app.js").read_text()
wasm = base64.b64encode((raiz / "web/pkg/fiscal_wasm_bg.wasm").read_bytes()).decode()
t = t.replace("/*__GLUE__*/", glue).replace("/*__WASM__*/", wasm).replace("/*__APP__*/", app)
saida = raiz / "demo/demo-leitor-fiscal.html"
saida.write_text(t)
print(saida, saida.stat().st_size)
# A página inicial do site na Netlify é a demonstração.
(raiz / "web/index.html").write_text(t)
