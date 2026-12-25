#!/usr/bin/env python3
"""Makes the sample photos of the browser version from their originals.

    python3 web/samples/make.py <folder with the originals, named as below>

Needs Pillow. The originals are on Wikimedia Commons, all CC0: see SOURCES.md. Each is
made smaller and loses everything the camera wrote in it. What it says instead, the
camera, the date and the place, is made up; places are only as exact as a town.
"""
import sys
from pathlib import Path
from PIL import Image
from PIL.TiffImagePlugin import IFDRational

SIDE, QUALITY = 1400, 74
HERE = Path(__file__).parent
CAMERA = ("BridgeCraft", "Sample camera")

# folder/name: original, when, latitude, longitude, (aperture, 1/seconds, ISO, focal length)
PHOTOS = {
    "World trip/Evening tree": ("DSC_4103", "2025:02:18 18:04:12", 10.98, -63.94, (8, 125, 100, 35)),
    "World trip/Sea cave": ("DSC_4105", "2025:06:11 10:37:53", -22.97, -42.02, (5.6, 200, 200, 50)),
    "World trip/Harbour at night": ("DSC_4111", "2025:04:02 20:29:05", 22.29, 114.17, (11, 1, 200, 28)),
    "World trip/Boats at sunset": ("DSC_4112", "2025:02:19 18:21:33", 11.08, -63.97, (5.6, 640, 100, 70)),
    "World trip/River valley": ("DSC_4117", "2025:08:28 13:12:50", 47.2, -71.38, (8, 320, 100, 20)),
    "World trip/Peaks in the clouds": ("DSC_4121", "2025:09:15 10:57:22", 46.8, 10.28, (7.1, 1000, 100, 85)),
    "World trip/Cable car": ("DSC_4122", "2025:06:12 16:40:18", -22.95, -43.16, (8, 250, 100, 50)),
    "World trip/Chain bridge": ("DSC_4123", "2025:05:23 21:48:09", 47.5, 19.04, (10, 2, 100, 32)),
    "World trip/Watch tower": ("DSC_4125", "2025:05:30 12:15:47", 36.99, -3.89, (9, 500, 100, 45)),
    "Wildlife/Gulf fritillary": ("DSC_4101", "2025:02:21 12:41:13", 10.98, -63.94, (6.3, 200, 200, 105)),
    "Wildlife/Mountain bull": ("DSC_4106", "2025:03:07 09:18:26", 8.63, -71.03, (8, 500, 100, 135)),
    "Wildlife/Green iguana": ("DSC_4108", "2025:02:22 12:17:21", 11.0, -64.0, (5.6, 320, 200, 200)),
    "Wildlife/Ladybird": ("DSC_4110", "2025:09:03 10:38:15", 46.81, -71.21, (4, 250, 200, 105)),
    "Wildlife/Hummingbird": ("DSC_4115", "2025:02:23 07:55:02", 11.0, -64.0, (5.6, 1600, 400, 400)),
    "Wildlife/Peacock": ("DSC_4118", "2025:03:10 13:52:58", 10.07, -69.32, (4, 400, 200, 200)),
    "Wildlife/Patch butterfly": ("DSC_4126", "2025:03:11 11:06:37", 10.07, -69.32, (7.1, 160, 200, 105)),
    "To sort/DSC_4107": ("DSC_4107", "2025:08:13 16:35:29", 46.81, -71.21, (6.3, 100, 100, 60)),
    "To sort/DSC_4114": ("DSC_4114", "2025:07:22 16:25:41", 46.92, -70.96, (8, 320, 100, 40)),
    "To sort/DSC_4120": ("DSC_4120", "2025:06:10 21:14:28", -22.51, -43.18, (2.8, 30, 1600, 24)),
}


def details(when, latitude, longitude, shot):
    aperture, speed, iso, length = shot
    exif = Image.Exif()
    exif[0x010F], exif[0x0110], exif[0x0132] = *CAMERA, when
    exif.get_ifd(0x8769).update({0x829A: IFDRational(1, speed), 0x829D: IFDRational(round(aperture * 10), 10), 0x8827: iso, 0x9003: when, 0x920A: IFDRational(length)})
    dms = lambda d: (int(d), int(d * 60 % 60), round(d * 3600 % 60, 1))
    exif.get_ifd(0x8825).update({1: "NS"[latitude < 0], 2: dms(abs(latitude)), 3: "EW"[longitude < 0], 4: dms(abs(longitude))})
    return exif


for name, (original, *about) in PHOTOS.items():
    photo = Image.open(Path(sys.argv[1]) / f"{original}.jpg").convert("RGB")
    photo.thumbnail((SIDE, SIDE), Image.LANCZOS)
    to = HERE / f"{name}.webp"
    to.parent.mkdir(exist_ok=True)
    photo.save(to, quality=QUALITY, method=6, exif=details(*about))
