"""S2 아이콘(icon.svg와 같은 모양)을 크기별로 그려 app.ico와 화면용 RGBA 파일을 만든다.
16×16 칸 좌표로 그린 뒤 8배로 크게 그려 줄이므로 작은 크기에서도 매끄럽다.
실행: python assets/icon/make_icon.py   (Pillow 필요, 글꼴은 Windows의 맑은 고딕 굵게)"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
FONT = r"C:\Windows\Fonts\malgunbd.ttf"
BG, EDGE, GREEN, WHITE = (30, 41, 59, 255), (52, 211, 153, 255), (52, 211, 153, 255), (255, 255, 255, 255)


def draw(size: int) -> Image.Image:
    ss = 8
    k = size * ss / 16  # 16칸 좌표 → 픽셀
    img = Image.new("RGBA", (size * ss, size * ss), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # 바탕과 테두리 (svg: x=.5 y=.5 w=15 h=15 rx=3.2 stroke 1 → 바깥 0~16, 굵기 1. PIL은 테두리를 안쪽으로 그린다)
    d.rounded_rectangle([0, 0, 16 * k - 1, 16 * k - 1], radius=3.7 * k, fill=BG, outline=EDGE, width=max(1, round(1.0 * k)))
    # 프롬프트 ">" (svg: M3 4.5 l3 3.5 -3 3.5, 굵기 1.8, 둥근 끝)
    pts = [(3 * k, 4.5 * k), (6 * k, 8 * k), (3 * k, 11.5 * k)]
    w = round(1.8 * k)
    d.line(pts, fill=GREEN, width=w, joint="curve")
    for x, y in (pts[0], pts[2]):
        d.ellipse([x - w / 2, y - w / 2, x + w / 2, y + w / 2], fill=GREEN)
    # "가": 테두리 안쪽(1~15칸)의 오른쪽 절반 가운데에 맞춘다. 글자 상자로 재서 넘치지 않게 한다
    font = ImageFont.truetype(FONT, round(7.4 * k))
    l, t, r, b = d.textbbox((0, 0), "가", font=font)
    cx, cy = 10.9 * k, 8.1 * k
    d.text((cx - (l + r) / 2, cy - (t + b) / 2), "가", font=font, fill=WHITE)
    return img.resize((size, size), Image.LANCZOS)


def main():
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    imgs = {s: draw(s) for s in sizes}
    imgs[256].save(HERE / "app.ico", sizes=[(s, s) for s in sizes], append_images=[imgs[s] for s in sizes[:-1]])
    imgs[256].save(HERE / "icon-256.png")
    imgs[32].save(HERE / "icon-32.png")
    # 프로그램이 include_bytes로 읽는 날 RGBA(가로·세로는 파일 이름의 숫자)
    for s in (32, 64):
        (HERE / f"icon-{s}.rgba").write_bytes(imgs[s].tobytes())
    print("ok", sorted(p.name for p in HERE.iterdir()))


if __name__ == "__main__":
    main()
