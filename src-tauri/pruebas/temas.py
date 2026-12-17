# Compara las capturas de pruebas/temas.js: para cada tema, Electron y Rust lado a lado y la diferencia aumentada.
# Uso: python src-tauri/pruebas/temas.py <carpeta de trabajo>
# Escribe <trabajo>/comparar/<tema>.png (Electron | Rust | diferencia), <trabajo>/comparar/todos.png (miniaturas) y un
# resumen: qué parte de la pantalla cambia (píxeles con más de 24 de diferencia en algún color).
import sys
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw

trabajo = Path(sys.argv[1])
e_dir, r_dir, salida = trabajo / "electron", trabajo / "rust", trabajo / "comparar"
salida.mkdir(exist_ok=True)
UMBRAL = 24
filas = []
for e in sorted(e_dir.glob("*.png")):
    r = r_dir / e.name
    if not r.exists():
        print(f"{e.stem:10} falta la captura de Rust")
        continue
    a, b = Image.open(e).convert("RGB"), Image.open(r).convert("RGB")
    if a.size != b.size:
        print(f"{e.stem:10} tamaños distintos {a.size} {b.size}")
        continue
    d = ImageChops.difference(a, b)
    mascara = d.point(lambda v: 255 if v > UMBRAL else 0).convert("L")
    # un píxel cuenta si alguno de sus tres colores pasa el umbral
    canales = [c.point(lambda v: 255 if v > UMBRAL else 0) for c in d.split()]
    union = ImageChops.lighter(ImageChops.lighter(canales[0], canales[1]), canales[2])
    distintos = sum(1 for v in union.getdata() if v)
    pct = 100 * distintos / (a.size[0] * a.size[1])
    caja = union.getbbox()
    w, h = a.size[0] // 3, a.size[1] // 3
    lienzo = Image.new("RGB", (w * 3, h + 28), (20, 20, 20))
    lienzo.paste(a.resize((w, h)), (0, 28))
    lienzo.paste(b.resize((w, h)), (w, 28))
    resaltado = Image.composite(Image.new("RGB", a.size, (255, 40, 40)), a.point(lambda v: v // 4), union)
    lienzo.paste(resaltado.resize((w, h)), (w * 2, 28))
    ImageDraw.Draw(lienzo).text((8, 8), f"{e.stem}: Electron | Rust | diferencia ({pct:.2f} % de la pantalla)", fill=(255, 255, 255))
    lienzo.save(salida / e.name)
    filas.append((e.stem, pct, caja))
    print(f"{e.stem:10} {pct:6.2f} %  zona {caja}")

# Todas en una hoja: cada tema en miniatura, Electron | Rust | diferencia.
if filas:
    mini = [Image.open(salida / f"{t}.png") for t, _, _ in filas]
    mw, mh = mini[0].size[0] // 2, mini[0].size[1] // 2
    col = 2
    hoja = Image.new("RGB", (mw * col, mh * ((len(mini) + col - 1) // col)), (0, 0, 0))
    for i, m in enumerate(mini):
        hoja.paste(m.resize((mw, mh)), ((i % col) * mw, (i // col) * mh))
    hoja.save(salida / "todos.png")
    print(f"\n{len(filas)} temas; mayor diferencia: {max(filas, key=lambda x: x[1])[0]} ({max(p for _, p, _ in filas):.2f} %)")
