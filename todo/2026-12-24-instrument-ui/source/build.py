"""Packs mockups.js, its pictures and the font into ../index.html, one file that opens offline. Run from this folder."""
import base64, json, pathlib

HERE = pathlib.Path(__file__).parent
ICONS = HERE / "../../../icons/cards"


def uri(path, kind):
    return f"data:{kind};base64," + base64.b64encode(path.read_bytes()).decode()


images = {p.stem: uri(p, "image/webp") for p in sorted((HERE / "images").glob("*.webp"))}
for name in "race garage multiplayer roam stats settings reset_road engine_swap gearbox aero nitrous repair turbo".split():
    images[name] = uri(ICONS / f"{name}.png", "image/png")
page = (HERE / "page.html").read_text()
for mark, text in [("@FONT@", uri(HERE / "../../../fonts/Jersey10.ttf", "font/ttf")), ("@JS@", (HERE / "mockups.js").read_text()), ("@IMAGES@", json.dumps(images))]:
    page = page.replace(mark, text)
(HERE / "../index.html").write_text(page)
