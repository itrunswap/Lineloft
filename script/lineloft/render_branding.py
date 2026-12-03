#!/usr/bin/env python3

from pathlib import Path

from PIL import Image, ImageDraw


ROOT = Path(__file__).resolve().parents[2]
CANVAS_SIZE = 96
CORNER_RADIUS = 21
BACKGROUND = "#252927"
UPPER_LINE = "#DCF55C"
LOWER_LINE = "#ADBAC2"
MARK = (
    ((17, 36), (34, 36), (50, 20), (79, 20), (79, 34), (56, 34), (40, 50), (17, 50)),
    ((17, 62), (38, 62), (54, 46), (79, 46), (79, 60), (60, 60), (44, 76), (17, 76)),
)
WINDOWS_SIZES = [(size, size) for size in (16, 24, 32, 48, 64, 128, 256)]


def polygons():
    return "".join(
        '<polygon fill="white" points="' + " ".join(f"{x},{y}" for x, y in line) + '"/>'
        for line in MARK
    )


def draw_icon():
    scale = 24
    edge = CANVAS_SIZE * scale
    image = Image.new("RGBA", (edge, edge))
    drawing = ImageDraw.Draw(image)
    drawing.rounded_rectangle(
        (0, 0, edge - 1, edge - 1), radius=CORNER_RADIUS * scale, fill=BACKGROUND
    )
    for points, color in zip(MARK, (UPPER_LINE, LOWER_LINE), strict=True):
        drawing.polygon([(x * scale, y * scale) for x, y in points], fill=color)
    return image.resize((1024, 1024), Image.Resampling.LANCZOS)


def save_ico(image, path):
    image.resize((256, 256), Image.Resampling.LANCZOS).save(path, sizes=WINDOWS_SIZES)


def main():
    images = ROOT / "assets/images"
    resources = ROOT / "crates/lineloft/resources"
    branding = resources / "branding"
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">{polygons()}</svg>\n'
    (images / "lineloft_logo.svg").write_text(svg, encoding="utf-8")
    (ROOT / "assets/icons/ai_lineloft.svg").write_text(svg, encoding="utf-8")
    (ROOT / "assets/icons/lineloft_agent.svg").write_text(svg, encoding="utf-8")

    image = draw_icon()
    image.save(branding / "app-icon.png")
    image.save(branding / "app-icon.icns")
    save_ico(image, branding / "app-icon.ico")
    image.resize((128, 128), Image.Resampling.LANCZOS).save(images / "lineloft_badge.png")
    image.resize((64, 64), Image.Resampling.LANCZOS).save(ROOT / "docs/theme/favicon.png")

    for variant in ("", "-dev", "-preview", "-nightly"):
        image.resize((512, 512), Image.Resampling.LANCZOS).save(resources / f"app-icon{variant}.png")
        image.save(resources / f"app-icon{variant}@2x.png")
        save_ico(image, resources / "windows" / f"app-icon{variant}.ico")
    save_ico(image, ROOT / "crates/auto_update_helper/app-icon.ico")

    document = Image.new("RGBA", (512, 512))
    drawing = ImageDraw.Draw(document)
    drawing.rounded_rectangle((89, 30, 422, 482), radius=37, fill="#F2F4EC", outline="#ADBAC2", width=8)
    document.alpha_composite(image.resize((232, 232), Image.Resampling.LANCZOS), (140, 140))
    document.save(resources / "Document.icns")


if __name__ == "__main__":
    main()
