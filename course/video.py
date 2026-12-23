"""Exports a chapter as a video (1920 by 1080, 30 frames a second) with subtitles.

    python course/video.py 01-say OUTPUT-FOLDER

Needs Chrome, ffmpeg and `pip install playwright`. Run voice.mjs first.
"""
import base64
import functools
import http.server
import math
import multiprocessing
import pathlib
import subprocess
import sys
import tempfile
import threading

from playwright.sync_api import Page, Playwright, sync_playwright

SITE = pathlib.Path(__file__).resolve().parent.parent / "site"
FRAMES_A_SECOND = 30
WORKERS = 4
BATCH = 15

OPEN = """async (id) => {
  const { makeFilm } = await import('./film.js');
  const { drawFrame, WIDTH, HEIGHT } = await import('./draw.js');
  const { default: chapter } = await import(`./course/${id}.js`);
  const { lengths } = await (await fetch(`course/${id}.json`)).json();
  const canvas = Object.assign(document.createElement('canvas'), { width: WIDTH, height: HEIGHT });
  const ctx = canvas.getContext('2d');
  const film = makeFilm(chapter, lengths);
  window.frame = (t) => { drawFrame(ctx, film, t); return canvas.toDataURL('image/jpeg', 0.95).split(',')[1]; };
  return { length: film.length, beats: film.beats };
}"""


class Quiet(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".js": "text/javascript"}

    def log_message(self, *_: object) -> None:
        pass


class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 128  # every worker's browser asks for all the chapters at once


def open_film(play: Playwright, port: int, chapter: str) -> tuple[Page, dict]:
    page = play.chromium.launch(channel="chrome").new_page()
    page.goto(f"http://127.0.0.1:{port}/course.html")
    return page, page.evaluate(OPEN, chapter)


def draw_part(port: int, chapter: str, first: int, last: int, path: str) -> None:
    """Draws frames `first` up to `last` into a video without sound."""
    command = ["ffmpeg", "-v", "error", "-y", "-f", "image2pipe", "-c:v", "mjpeg", "-r", str(FRAMES_A_SECOND), "-i", "-",
               "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
               "-c:v", "libx264", "-preset", "fast", "-crf", "17", "-threads", "3", path]
    with sync_playwright() as play, subprocess.Popen(command, stdin=subprocess.PIPE) as ffmpeg:
        page, _ = open_film(play, port, chapter)
        for start in range(first, last, BATCH):
            times = [n / FRAMES_A_SECOND for n in range(start, min(last, start + BATCH))]
            for image in page.evaluate("(times) => times.map(window.frame)", times):
                ffmpeg.stdin.write(base64.b64decode(image))
        ffmpeg.stdin.close()
        if ffmpeg.wait():
            raise RuntimeError("ffmpeg could not make the video")


def stamp(seconds: float) -> str:
    ms = round(seconds * 1000)
    return f"{ms // 3600000:02}:{ms // 60000 % 60:02}:{ms // 1000 % 60:02},{ms % 1000:03}"


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit("Use: python course/video.py CHAPTER OUTPUT-FOLDER")
    chapter, folder = sys.argv[1], pathlib.Path(sys.argv[2])
    folder.mkdir(parents=True, exist_ok=True)
    server = Server(("127.0.0.1", 0), functools.partial(Quiet, directory=str(SITE)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = server.server_address[1]
    with sync_playwright() as play:
        _, film = open_film(play, port, chapter)
    subtitles = (f"{i}\n{stamp(b['start'])} --> {stamp(b['start'] + b['spoken'] + 0.3)}\n{b['say']}\n" for i, b in enumerate(film["beats"], 1))
    (folder / f"{chapter}.srt").write_text("\n".join(subtitles), encoding="utf8")

    frames = math.ceil(film["length"] * FRAMES_A_SECOND)
    cuts = [frames * i // WORKERS for i in range(WORKERS + 1)]
    with tempfile.TemporaryDirectory() as temporary:
        parts = [str(pathlib.Path(temporary, f"{i}.mp4")) for i in range(WORKERS)]
        with multiprocessing.Pool(WORKERS) as pool:
            pool.starmap(draw_part, [(port, chapter, cuts[i], cuts[i + 1], parts[i]) for i in range(WORKERS)])
        listing = pathlib.Path(temporary, "parts.txt")
        listing.write_text("".join(f"file '{pathlib.Path(p).as_posix()}'\n" for p in parts), encoding="utf8")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(listing), "-i", str(SITE / "course" / f"{chapter}.m4a"),
                        "-c", "copy", "-movflags", "+faststart", str(folder / f"{chapter}.mp4")], check=True)
    server.shutdown()


if __name__ == "__main__":
    main()
