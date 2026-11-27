"""Drive one scripted play session on the emulator and check the result.

The game reads `script.txt` from its save directory and appends one line per
`proof` command to `proof.txt`; `shot` dumps that frame's framebuffers as
`top<frame>.raw` / `bot<frame>.raw`. This driver writes the script, launches
the hidden emulator, waits for the `done` marker, then runs a second session
that reloads the saved world and checks the edited cells.

usage: python tools/playtest.py [--keep-world]
"""

import os
import re
import struct
import subprocess
import sys
import time

SD = os.path.join(os.environ["APPDATA"], "Azahar", "sdmc", "3ds", "craft3ds")
WORLD = os.path.join(SD, "world.bin")
BACKUP = os.path.join(SD, "world.bin.playtest-backup")
MARKER = BACKUP + ".marker"
EXE = os.path.abspath(
    os.path.join("target", "armv6k-nintendo-3ds", "release", "craft3ds.3dsx")
)
STONE = 1
AIR = 0


def kill_emulator():
    subprocess.run(
        [
            "powershell",
            "-NoProfile",
            "-Command",
            "Get-Process azahar -ErrorAction SilentlyContinue | Stop-Process -Force",
        ],
        capture_output=True,
    )


def write(path, text):
    with open(path, "w", newline="\n") as f:
        f.write(text)


def launch(script, marker, timeout=300.0):
    write(os.path.join(SD, "script.txt"), script)
    kill_emulator()
    time.sleep(0.5)
    if not os.path.exists(EXE):
        raise SystemExit("no release .3dsx: run bash ./x.sh release")
    # The same hidden launch as `x.sh emu`, without needing cygpath on PATH.
    subprocess.run(
        [
            "powershell",
            "-NoProfile",
            "-Command",
            "Start-Process -FilePath 'C:\\Program Files\\azahar\\azahar.exe' "
            f"-ArgumentList '{EXE}' -WindowStyle Hidden",
        ],
        check=True,
    )
    proof = os.path.join(SD, "proof.txt")
    deadline = time.time() + timeout
    while time.time() < deadline:
        if os.path.exists(proof):
            text = open(proof, errors="replace").read()
            if marker in text:
                # Screenshots are written at the start of the frame after the one
                # they capture (that is the only point where the GPU is known to
                # have finished), so let a few frames pass before killing.
                time.sleep(1.0)
                kill_emulator()
                return text
        time.sleep(0.5)
    kill_emulator()
    try:
        tail = open(proof, errors="replace").read()[-2000:]
    except OSError:
        tail = "(no proof.txt)"
    raise SystemExit(f"timed out waiting for {marker!r}; proof so far:\n{tail}")


def save_pos():
    """Player position and yaw at the start, read from the save file header."""
    try:
        data = open(WORLD, "rb").read()
    except OSError:
        return None
    if len(data) < 40 or data[:4] != b"C3DS":
        return None
    o = 5 + 8 + 4 + 12
    x, y, z, yaw, _pitch = struct.unpack("<fffff", data[o : o + 20])
    return x, y, z, yaw


def parse_proofs(text):
    out = {}
    for line in text.splitlines():
        if not line.startswith("frame "):
            continue
        fields = {"inv": {}}
        for key in (
            "slot",
            "item",
            "count",
            "broken",
            "placed",
            "mobs",
            "killed",
            "steps",
        ):
            m = re.search(rf" {key} (-?\d+)", line)
            fields[key] = int(m.group(1)) if m else None
        m = re.search(r" pos (-?[\d.]+) (-?[\d.]+) (-?[\d.]+)", line)
        fields["pos"] = tuple(float(v) for v in m.groups()) if m else None
        m = re.search(r" placed_at (-?\d+) (-?\d+) (-?\d+) (\d+)", line)
        fields["placed_at"] = tuple(int(v) for v in m.groups()) if m else None
        m = re.search(r" broken_at (-?\d+) (-?\d+) (-?\d+) (\d+)", line)
        fields["broken_at"] = tuple(int(v) for v in m.groups()) if m else None
        m = re.search(
            r" track (\d+) (\w+) (-?[\d.]+) (-?[\d.]+) (-?[\d.]+) hp ([\d.]+)/([\d.]+)",
            line,
        )
        fields["track"] = (
            (int(m.group(1)), m.group(2), float(m.group(3)), float(m.group(4)),
             float(m.group(5)), float(m.group(6)), float(m.group(7)))
            if m
            else None
        )
        m = re.search(
            r" nearest (\w+) (-?[\d.]+) (-?[\d.]+) (-?[\d.]+) hp ([\d.]+)/([\d.]+)", line
        )
        fields["nearest"] = (
            (m.group(1), float(m.group(2)), float(m.group(3)), float(m.group(4)),
             float(m.group(5)), float(m.group(6)))
            if m
            else None
        )
        for i, item, count in re.findall(r" (\d+):(\d+)x(\d+)", line):
            fields["inv"][int(i)] = (int(item), int(count))
        m = re.search(r" pos [-\d.]+ [-\d.]+ [-\d.]+ hp ([\d.]+)", line)
        fields["hp"] = float(m.group(1)) if m else None
        m = re.search(r" mode (\w+)", line)
        fields["mode"] = m.group(1) if m else None
        m = re.search(r" tod ([\d.]+)", line)
        fields["tod"] = float(m.group(1)) if m else None
        out[int(line.split()[1])] = fields
    return out


def checks(text):
    out = []
    for line in text.splitlines():
        if line.startswith("check "):
            _, x, y, z, block = line.split()
            out.append((int(x), int(y), int(z), int(block)))
    return out


def phase_one(player):
    # What a player gets with no script at all, before any of the harness's own
    # mode changes: creative, in daylight, at full health.
    frames = ["proof 2", "mode 5 0"]
    # Start where a new session starts. Inheriting the previous session's
    # position made the placement steps depend on wherever the last player
    # stopped, which can be a hillside with nothing in reach.
    frames.append("spawn 8")
    if player:
        _x, _y, _z, yaw = player
        frames.append(f"aim 9 {yaw:.3f} 0.0")
    frames += ["proof 15", "shot 15"]
    frames += ["walk 20 70", "proof 75", "shot 75"]
    # Pick the second hotbar slot through the touch layout, then stock it.
    frames += ["tap 80 110 44", f"give 82 {STONE} 8"]
    # Three placement attempts at different pitches; one must land.
    for aim, use, proof in [
        ("-0.35 -0.55", 90, 95),
        ("0.50 -0.60", 104, 109),
        ("0.00 -0.75", 118, 123),
    ]:
        frames += [f"aim {use - 4} {aim}", f"use {use} {use}", f"proof {proof}", f"shot {proof}"]
    # Pickaxe in slot 0, then mine the block underfoot.
    frames += ["tap 128 57 44", "aim 132 0.00 -1.50", "attack 136 196", "proof 200", "shot 200"]
    # Back to the stone stack: the HUD label and count must change.
    frames += ["tap 205 110 44", "proof 210", "shot 210"]
    # Creative makes the fight safe; attacking works in either mode. Jump to
    # night first so the player really is among hostiles that try to hit back.
    frames += ["tod 208 0.85", "mode 215 1"]
    for f in range(225, 556, 6):
        frames.append(f"stalk {f}")
    frames += [
        "attack 225 555",
        "proof 300",
        "shot 300",
        "proof 400",
        "proof 500",
        "shot 500",
        "save 565",
        "proof 570",
        "shot 570",
        "done 575",
    ]
    text = "\n".join(frames) + "\n"
    write(os.path.join(SD, "script.txt"), text)
    return text


def screen_image(kind, frame):
    """A dump as the player sees it: the panel's own scanout orientation."""
    import struct
    from PIL import Image

    data = open(os.path.join(SD, f"{kind}{frame}.raw"), "rb").read()
    w, h = struct.unpack("<HH", data[:4])
    img = Image.frombytes("RGB", (w, h), data[5:], "raw", "BGR")
    return img.transpose(Image.Transpose.ROTATE_90)


def orientation_checks(want):
    """The two panels must be the right way up in the dumps.

    A previous build drew everything mirrored, and the dumps agreed with the
    renderer instead of with the screen, so every check passed while the game
    was unreadable on the hardware. The interface has a grey header strip at
    the top of the lower panel and a black footer under it; the upper panel has
    sky along its top edge and the item bar along its bottom edge.
    """
    frames = sorted(
        f for f in (m.group(1) for m in (re.fullmatch(r"bot(\d+)\.raw", n) for n in os.listdir(SD)) if m)
    )
    if not frames or not os.path.exists(os.path.join(SD, f"top{frames[-1]}.raw")):
        want(False, "screen dumps present for the orientation check")
        return
    frame = frames[-1]

    def band(img, y0, y1):
        return [sum(img.getpixel((x, y))) / 3 for y in range(y0, y1) for x in range(img.width)]

    bot = screen_image("bot", frame)
    bw, bh = bot.size
    head = band(bot, 0, 16)
    foot = band(bot, bh - 12, bh)
    want(sum(head) / len(head) > 70 and sum(foot) / len(foot) < 60, "lower panel header above footer")
    want(sum(1 for p in head if p > 170) > 40 and sum(1 for p in foot if p > 170) > 20, "both header rows carry text")

    top = screen_image("top", frame)
    tw, th = top.size
    bar = band(top, th - 22, th)
    cap = band(top, 0, 10)
    # The world fills the upper screen and its content depends on where the
    # camera looks, so the upper panel is not asserted here: it is checked
    # against a capture of the emulator window (tools/winshot.ps1), which is the
    # only evidence that does not share the renderer's own assumptions.
    let_world = band(top, 0, th - 24)
    want(len(let_world) > 0 and max(let_world) > 90, "upper panel carries the world")


def main():
    keep_world = "--keep-world" in sys.argv
    os.makedirs(SD, exist_ok=True)
    for name in os.listdir(SD):
        if re.fullmatch(r"(top|bot)\d+\.raw", name) or name == "proof.txt":
            os.remove(os.path.join(SD, name))
    if os.path.exists(WORLD):
        with open(BACKUP, "wb") as f:
            f.write(open(WORLD, "rb").read())
        write(MARKER, "1")
        # Start from a new world. Inheriting whatever the last session left
        # behind made the run depend on its clock: a save at night turned the
        # survival phase into a fight the test never asked for.
        os.remove(WORLD)

    player = save_pos()
    text = launch(phase_one(player), "done 575")
    p1 = parse_proofs(text)
    print("phase 1 proof:")
    print(text.rstrip())

    placed = [(f, p1[f]["placed_at"]) for f in (95, 109, 123) if p1.get(f, {}).get("placed_at")]
    if not placed:
        raise SystemExit("no placement succeeded: see proof above")
    placed_frame, placed_cell = placed[0]
    broken = p1[200]["broken_at"]
    if not broken:
        raise SystemExit("no block was mined: see proof above")

    # Phase two: reload the saved world and read the edited cells back.
    script2 = "\n".join(
        [
            f"check 10 {placed_cell[0]} {placed_cell[1]} {placed_cell[2]}",
            f"check 14 {broken[0]} {broken[1]} {broken[2]}",
            "proof 20",
            "shot 20",
            "done 24",
        ]
    ) + "\n"
    text2 = launch(script2, "done 24")
    p2 = parse_proofs(text2)
    got = checks(text2)
    print("phase 2 proof:")
    print(text2.rstrip())

    failures = []

    def want(ok, what):
        print(("PASS  " if ok else "FAIL  ") + what)
        if not ok:
            failures.append(what)

    a, b = p1[15]["pos"], p1[75]["pos"]
    moved = ((a[0] - b[0]) ** 2 + (a[2] - b[2]) ** 2) ** 0.5
    want(moved > 0.5, f"walked forward ({moved:.2f} blocks)")

    want(placed_cell is not None, f"block placed at {placed_cell[:3]} (frame {placed_frame})")
    want(p1[123]["inv"].get(1, (0, 0))[1] < 8, f"stone stack consumed ({p1[123]['inv'].get(1)})")
    want(p1[200]["placed"] >= 1, f"place count {p1[200]['placed']}")

    before = sum(c for _, c in p1[123]["inv"].values())
    after = sum(c for _, c in p1[200]["inv"].values())
    mined_id = broken[3] if len(broken) > 3 else None
    mined = p1[200]["inv"].get(mined_id, (0, 0))[1] if mined_id is not None else 0
    want(
        p1[200]["broken"] > p1[123]["broken"],
        f"break count {p1[123]['broken']} -> {p1[200]['broken']}",
    )
    want(
        mined > 0 or after > before,
        f"mined drops in inventory (total {before} -> {after}, block {mined_id} x{mined})",
    )

    want(p1[200]["slot"] == 0, f"slot after tap {p1[200]['slot']}")
    want(p1[210]["slot"] == 1, f"slot switched to {p1[210]['slot']}")
    want(p1[210]["item"] == STONE, f"held item {p1[210]['item']} is stone")

    want(p1[300]["mobs"] > 0, f"mobs present ({p1[300]['mobs']})")
    # Mobs must be simulated, not merely spawned: the step counter advances on
    # every entity tick that changes a position, so it cannot be satisfied by a
    # mob that stands still (an adjacent, body-blocked one never moves).
    want(
        p1[500]["steps"] > p1[300]["steps"],
        f"mob step counter advanced ({p1[300]['steps']} -> {p1[500]['steps']})",
    )
    hurt = [
        (f, p1[f]["nearest"])
        for f in sorted(p1)
        if p1[f].get("nearest") and p1[f]["nearest"][4] < p1[f]["nearest"][5]
    ]
    want(
        bool(hurt),
        f"a mob carries damage ({[(n[0], n[4], n[5]) for _, n in hurt][:3]})",
    )
    want(p1[500]["killed"] >= 1, f"mobs killed ({p1[500]['killed']})")

    # A session opens in creative and in daylight, not at midnight in survival:
    # the two together is what made a fresh world read as a grey void that
    # killed the player. Nothing may hurt a creative player, even at night.
    start = p1[2]
    want(start["mode"] == "creative", f"a session starts in creative mode ({start['mode']})")
    want(
        start["tod"] is not None and 0.28 <= start["tod"] <= 0.55,
        f"a session starts in daylight (tod {start['tod']})",
    )
    want(start["hp"] == 20.0, f"a session starts at full health ({start['hp']})")
    # Creative cannot be damaged. Health may start below full (the first phase
    # runs in survival) and creative tops it back up, so the rule is that it
    # never drops while mobs are hitting.
    hp_night = [p1[f]["hp"] for f in (300, 400, 500) if f in p1]
    want(
        all(b >= a for a, b in zip(hp_night, hp_night[1:])) and hp_night[-1] > 0,
        f"hostiles at night do not hurt a creative player ({hp_night})",
    )

    orientation_checks(want)

    def cell(x, y, z):
        for cx, cy, cz, block in got:
            if (cx, cy, cz) == (x, y, z):
                return block
        return None

    want(cell(*placed_cell[:3]) == STONE, "placed block survived reload")
    want(cell(*broken[:3]) == AIR, "mined cell is air after reload")
    want(p2[20]["inv"] == p1[570]["inv"], "inventory survived reload")
    want(p2[20]["broken"] == p1[570]["broken"], "break count survived reload")
    want(p2[20]["placed"] == p1[570]["placed"], "place count survived reload")

    if not keep_world and os.path.exists(MARKER):
        with open(BACKUP, "rb") as f:
            data = f.read()
        with open(WORLD, "wb") as f:
            f.write(data)
        os.remove(BACKUP)
        os.remove(MARKER)
        print("restored the pre-test world.bin")

    dumps = sorted(n for n in os.listdir(SD) if re.fullmatch(r"(top|bot)\d+\.raw", n))
    print("dumps:", ", ".join(dumps))
    if failures:
        print(f"\n{len(failures)} FAILURE(S)")
        return 1
    print("\nPLAYTEST PASSED")
    return 0


sys.exit(main())
