"""Takes screenshots through Desktop Duplication on request: shots.ps1 writes <name>.req into
the output folder, this writes <name>-dda.png. GDI copies are black on the runner."""
import os, sys, time
import dxcam
from PIL import Image

out = sys.argv[1]
cam = dxcam.create(output_idx=0, output_color="RGB")
cam.start(target_fps=15, video_mode=True)
log = open(os.path.join(out, "grab.txt"), "a")
log.write(f"started {cam.width}x{cam.height}\n"); log.flush()
while not os.path.exists(os.path.join(out, "stop.req")):
    for f in os.listdir(out):
        if f.endswith(".req") and f != "stop.req":
            name = f[:-4]
            frame = None
            for _ in range(20):
                try:
                    frame = cam.get_latest_frame()
                except Exception as e:
                    log.write(f"error {name}: {e}\n"); log.flush()
                if frame is not None:
                    break
                time.sleep(0.05)
            if frame is None:
                os.remove(os.path.join(out, f))
                continue
            Image.fromarray(frame).save(os.path.join(out, name + "-dda.png"))
            os.remove(os.path.join(out, f))
            log.write(f"grabbed {name}\n"); log.flush()
    time.sleep(0.05)
cam.stop()
