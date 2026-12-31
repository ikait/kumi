"""検査に使う、小さな CMYK の色の定義（ICC プロファイル）を作る。実際の印刷の色を表すものではない。"""
import struct
from pathlib import Path

WHITE = (0.9642, 1.0, 0.8249)
# sRGB の原色を、D50 の白に合わせた値。
TO_XYZ = ((0.4361, 0.3851, 0.1431), (0.2225, 0.7169, 0.0606), (0.0139, 0.0971, 0.7141))
TO_RGB = ((3.1339, -1.6169, -0.4906), (-0.9788, 1.9161, 0.0335), (0.0719, -0.2290, 1.4052))


def multiply(rows, values):
    return [sum(a * b for a, b in zip(row, values)) for row in rows]


def lab(rgb):
    x, y, z = (value / white for value, white in zip(multiply(TO_XYZ, [v ** 2.2 for v in rgb]), WHITE))
    f = [v ** (1 / 3) if v > 0.008856 else 7.787 * v + 16 / 116 for v in (x, y, z)]
    return 116 * f[1] - 16, 500 * (f[0] - f[1]), 200 * (f[1] - f[2])


def rgb(l, a, b):
    y = (l + 16) / 116
    f = (y + a / 500, y, y - b / 200)
    xyz = [white * (v ** 3 if v > 0.2069 else (v - 16 / 116) / 7.787) for v, white in zip(f, WHITE)]
    return [min(max(v, 0), 1) ** (1 / 2.2) for v in multiply(TO_RGB, xyz)]


def table(inputs, outputs, grid, colors):
    """8 ビットの表。入力と出力の曲線は、値をそのまま通す。"""
    straight = bytes(range(256))
    unit = struct.pack(">9i", 65536, 0, 0, 0, 65536, 0, 0, 0, 65536)
    return (b"mft1" + bytes([0, 0, 0, 0, inputs, outputs, grid, 0]) + unit + straight * inputs
            + bytes(min(max(round(v), 0), 255) for color in colors for v in color) + straight * outputs)


def paper():
    for index in range(16):
        c, m, y, k = (index >> shift & 1 for shift in (3, 2, 1, 0))
        # 四色の墨と一色の墨を区別し、紙の白と墨の黒は、画面の白と黒より狭くする。
        shown = [0.1 * (1 - 0.5 * max(c, m, y)) + 0.85 * (1 - ink) * (1 - k) for ink in (c, m, y)]
        l, a, b = lab(shown)
        yield l * 2.55, a + 128, b + 128


def inks(grid=17):
    step = 255 / (grid - 1)
    for l in range(grid):
        for a in range(grid):
            for b in range(grid):
                shown = rgb(l * step / 2.55, a * step - 128, b * step - 128)
                k = (1 - max(shown)) * 0.8
                yield [255 * min((1 - v - k) / (1 - k), 1) for v in shown] + [255 * k]


def main():
    name = b"Kumi test CMYK\0"
    tags = {
        b"desc": b"desc" + bytes(4) + struct.pack(">I", len(name)) + name + bytes(12 + 67),
        b"cprt": b"text" + bytes(4) + b"CC0\0",
        b"wtpt": b"XYZ " + bytes(4) + struct.pack(">3i", *(round(v * 65536) for v in WHITE)),
        b"A2B0": table(4, 3, 2, paper()),
        b"B2A0": table(3, 4, 17, inks()),
    }
    start = 128 + 4 + 12 * len(tags)
    index, body = struct.pack(">I", len(tags)), b""
    for tag, data in tags.items():
        index += tag + struct.pack(">2I", start + len(body), len(data))
        body += data + bytes(-len(data) % 4)
    head = (struct.pack(">I4sI", start + len(body), b"\0" * 4, 0x02400000) + b"prtrCMYKLab "
            + struct.pack(">6H", 2026, 1, 1, 0, 0, 0) + b"acsp" + bytes(28)
            + struct.pack(">3i", *(round(v * 65536) for v in WHITE)))
    Path(__file__).with_name("test-cmyk.icc").write_bytes(head.ljust(128, b"\0") + index + body)


if __name__ == "__main__":
    main()
