# anathema.summyt.net

The landing page, in the summyt brand. Vite + React, prerendered to static HTML at build time, served as static assets by Cloudflare.

```
npm install
npm run dev        # http://localhost:5174
npm run build      # dist/, prerendered
npm run deploy     # build + wrangler deploy (needs Cloudflare access to summyt.net)
```

All copy is in `src/content.js`, including the story's chapters and the scroll ranges they show in.

## The scroll story

The page's opening is one camera move, rendered in Blender (Cycles) and scrubbed with scroll. The monitor turns around to show its back and the summyt Sunpeak, then the screen powers on. The camera pushes in to the loader's real boot text, then the kernel's, then orbits out. The monitor is a studio render; the screen shows real QEMU captures of Anathema booting, from `render/captures/`.

```
blender -b -P render/monitor.py -- $PWD/render/captures/kernel.png $PWD/render/captures/loader.png OUT --frames 160 --samples 32 --size 1280x720
npm run frames -- OUT     # webp frame sets in public/story/{1280,720}/, og.png
```

On an M3 Pro a frame takes a few seconds. `--only 0,67,96` renders a few frames for a quick look, and `--from N` resumes. The camera path is the `KEYS` table in `render/monitor.py`; if you change it, keep the chapter ranges in `src/content.js` in step.
