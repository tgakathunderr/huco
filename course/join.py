"""Joins the chapters' videos into the full course, without encoding them again.

    python course/join.py FOLDER

FOLDER is where video.py put the chapters. Writes there: full-course.mp4,
full-course.srt, and full-course.txt with the times of the chapters, for YouTube.
"""
import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
STAMP = re.compile(r"(\d+):(\d\d):(\d\d),(\d{3})")
LIST = "import { CHAPTERS } from './site/course/index.js'; console.log(JSON.stringify(CHAPTERS.map(({ title, film }) => [film.id, title])));"


def chapters() -> list[list[str]]:
    """Every chapter's id and title, in order."""
    listed = subprocess.run(["node", "--input-type=module", "-e", LIST], cwd=ROOT, check=True, capture_output=True, encoding="utf8")
    return json.loads(listed.stdout)


def length_of(video: pathlib.Path) -> float:
    """How many seconds a video is."""
    command = ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(video)]
    return float(subprocess.run(command, check=True, capture_output=True, encoding="utf8").stdout)


def later(subtitles: str, seconds: float, first: int) -> list[str]:
    """The same subtitles, `seconds` later and counted from `first`."""
    def move(match: re.Match[str]) -> str:
        hours, minutes, secs, ms = map(int, match.groups())
        total = ((hours * 60 + minutes) * 60 + secs) * 1000 + ms + round(seconds * 1000)
        return f"{total // 3600000:02}:{total // 60000 % 60:02}:{total // 1000 % 60:02},{total % 1000:03}"

    blocks = subtitles.strip().split("\n\n")
    return [f"{first + i}\n{STAMP.sub(move, block.split(chr(10), 1)[1])}" for i, block in enumerate(blocks)]


def clock(seconds: float) -> str:
    """A time as YouTube writes it: 4:05, or 1:04:05."""
    whole = int(seconds)
    hours = f"{whole // 3600}:" if whole >= 3600 else ""
    return f"{hours}{whole // 60 % 60:0{2 if hours else 1}}:{whole % 60:02}"


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit("Use: python course/join.py FOLDER")
    folder = pathlib.Path(sys.argv[1])
    videos = [(folder / f"{name}.mp4", title) for name, title in chapters()]
    missing = [video.name for video, _ in videos if not video.exists()]
    if missing:
        sys.exit(f"Export these with video.py first: {', '.join(missing)}")

    start, subtitles, times = 0.0, [], []
    for video, title in videos:
        times.append(f"{clock(start)} {title}")
        subtitles += later(video.with_suffix(".srt").read_text(encoding="utf8"), start, len(subtitles) + 1)
        start += length_of(video)
    (folder / "full-course.srt").write_text("\n\n".join(subtitles) + "\n", encoding="utf8")
    (folder / "full-course.txt").write_text("\n".join(times) + "\n", encoding="utf8")

    with tempfile.TemporaryDirectory() as temporary:
        listing = pathlib.Path(temporary, "videos.txt")
        listing.write_text("".join(f"file '{video.resolve().as_posix()}'\n" for video, _ in videos), encoding="utf8")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(listing),
                        "-c", "copy", "-movflags", "+faststart", str(folder / "full-course.mp4")], check=True)


if __name__ == "__main__":
    main()
