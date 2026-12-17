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
# No site (Netlify) a página não usa script embutido, por causa da política de
# segurança (CSP): index.html carrega demo.js, que importa o WebAssembly de pkg/.
tpl = (raiz / "demo/template.html").read_text()
inicio = tpl.index('<script type="module">')
fim = tpl.index("</script>", inicio) + len("</script>")
(raiz / "web/index.html").write_text(tpl[:inicio] + '<script type="module" src="./demo.js"></script>' + tpl[fim:])
(raiz / "web/demo.js").write_text(
    'import init, { detectar_formato, texto_pdf, ler_qr_rgba, consolidar, url_autorizada, validar_chave, ler_qr_quadro } from "./pkg/fiscal_wasm.js";\n'
    "await init();\n"
    "const W = { detectar_formato, texto_pdf, ler_qr_rgba, consolidar, url_autorizada, validar_chave, ler_qr_quadro };\n"
    + app + "\niniciar();\n"
)
