import { useEffect, useRef, useState } from "react";
import { m, useMotionValueEvent, useReducedMotion, useScroll, useTransform } from "motion/react";
import { ArrowUpRightIcon, DiscordLogoIcon } from "@phosphor-icons/react";
import { story, hero, cta } from "../content.js";

// the scroll story. one camera move rendered in blender (site/render/monitor.py) is pinned to
// the viewport and scrubbed by scroll: the monitor turns around, powers on, the camera pushes
// in to the loader's and then the kernel's real boot text, orbits out and settles. each
// chapter's words fade in over its part of the move.
//
// frames load progressively (every 16th first, then the gaps), and the nearest loaded frame
// is drawn, so the story is scrubbable almost at once. the first frame is a plain <img> in the
// server-rendered html: it is the largest paint and works without js. reduced motion holds
// one still per chapter instead of moving the camera continuously.

const pad = (i) => String(i).padStart(3, "0");
const ORDER = (() => {
  const seen = new Set();
  const out = [];
  for (const step of [16, 8, 4, 2, 1]) {
    for (let i = 0; i < story.frames; i += step) if (!seen.has(i)) seen.add(i), out.push(i);
  }
  if (!seen.has(story.frames - 1)) out.push(story.frames - 1);
  return out;
})();

function Chapter({ progress, c, children }) {
  const fade = 0.03;
  const first = c.from === 0;
  const range = first ? [0, c.to, c.to + fade] : [c.from - fade, c.from, c.to, c.to + fade];
  const opacity = useTransform(progress, range, first ? [1, 1, 0] : [0, 1, 1, 0]);
  const y = useTransform(progress, range, first ? [0, 0, -24] : [24, 0, 0, -24]);
  return (
    <m.div className={`chapter chapter--${c.place}`} style={{ opacity, y }} aria-hidden={undefined}>
      {children}
    </m.div>
  );
}

export default function Story() {
  const ref = useRef(null);
  const canvas = useRef(null);
  const frames = useRef([]);
  const want = useRef(0);
  const shown = useRef(-1);
  const [ready, setReady] = useState(false);
  const still = !!useReducedMotion();
  const { scrollYProgress } = useScroll({ target: ref, offset: ["start start", "end end"] });
  // the opening: the monitor starts lower and smaller under the headline, then rises
  const lift = useTransform(scrollYProgress, [0, 0.13], ["16vh", "0vh"]);
  const size = useTransform(scrollYProgress, [0, 0.13], [0.82, 1]);

  function nearest(i) {
    for (let d = 0; d < story.frames; d++) {
      for (const j of [i - d, i + d]) {
        const img = frames.current[j];
        if (img && img.complete && img.naturalWidth) return j;
      }
    }
    return -1;
  }

  function draw(force = false) {
    const el = canvas.current;
    if (!el) return;
    const j = nearest(want.current);
    if (j < 0 || (j === shown.current && !force)) return;
    const img = frames.current[j];
    const cw = el.width;
    const ch = el.height;
    const portrait = cw < ch;
    // landscape: cover the viewport. portrait: show most of the width, a little zoomed
    const s = portrait ? Math.max(cw / img.naturalWidth, ch / img.naturalHeight) * 0.56 : Math.max(cw / img.naturalWidth, ch / img.naturalHeight);
    const w = img.naturalWidth * s;
    const h = img.naturalHeight * s;
    const ctx = el.getContext("2d");
    ctx.clearRect(0, 0, cw, ch);
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, (cw - w) / 2, (ch - h) * (portrait ? 0.42 : 0.5), w, h);
    shown.current = j;
    if (!ready) setReady(true);
  }

  // size the canvas to the viewport, and redraw on resize
  useEffect(() => {
    const el = canvas.current;
    const fit = () => {
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      el.width = Math.round(el.clientWidth * dpr);
      el.height = Math.round(el.clientHeight * dpr);
      draw(true);
    };
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // load the frame set that suits the screen, coarse to fine
  useEffect(() => {
    const el = canvas.current;
    const dir = Math.max(el.clientWidth, el.clientHeight * (16 / 9) * 0.56) * Math.min(window.devicePixelRatio || 1, 2) > 900 ? story.large : story.small;
    const list = [];
    frames.current = list;
    let alive = true;
    let k = 0;
    const next = () => {
      if (!alive || k >= ORDER.length) return;
      const i = ORDER[k++];
      const img = new Image();
      img.decoding = "async";
      img.onload = img.onerror = () => {
        if (!alive) return;
        if (Math.abs(i - want.current) < Math.abs(shown.current - want.current) || shown.current < 0) draw(true);
        next();
      };
      img.src = `${dir}/frame_${pad(i)}.webp`;
      list[i] = img;
    };
    for (let n = 0; n < 6; n++) next(); // six requests in flight
    return () => {
      alive = false;
    };
  }, []);

  useMotionValueEvent(scrollYProgress, "change", (v) => {
    let t = v;
    if (still) {
      const c = story.chapters.find((c) => v <= c.to + 0.015) ?? story.chapters.at(-1);
      t = c.hold;
    }
    want.current = Math.round(t * (story.frames - 1));
    draw();
  });

  return (
    <section id="story" className="story" ref={ref} aria-label="How Anathema boots macOS">
      <div className="story__pin">
        <m.div className="story__stage" style={{ y: lift, scale: size }}>
          <img
            className={ready ? "story__poster is-hidden" : "story__poster"}
            src={`${story.large}/frame_000.webp`}
            width={story.width}
            height={story.height}
            alt={story.alt}
            fetchPriority="high"
          />
          <canvas ref={canvas} className="story__canvas" aria-hidden="true" />
        </m.div>

        <div className="story__chapters">
          {story.chapters.map((c) =>
            c.place === "hero" ? (
              <Chapter key="hero" progress={scrollYProgress} c={c}>
                <p className="eyebrow">{hero.eyebrow}</p>
                <h1>{hero.title}</h1>
                <p className="hero__sub">{hero.sub}</p>
                <div className="hero__ctas">
                  <a className="btn btn--primary btn--large" href={cta.discord.href}>
                    <DiscordLogoIcon size={20} weight="fill" aria-hidden="true" />
                    {cta.discord.label}
                  </a>
                  <a className="btn btn--ghost btn--large" href={cta.github.href}>
                    {cta.github.label}
                    <ArrowUpRightIcon size={18} aria-hidden="true" />
                  </a>
                </div>
              </Chapter>
            ) : (
              <Chapter key={c.title} progress={scrollYProgress} c={c}>
                <div className="chapter__card">
                  {c.kicker && (
                    <p className="chapter__kicker tok" translate="no">
                      {c.kicker}
                    </p>
                  )}
                  <h2>{c.title}</h2>
                  <p>{c.text}</p>
                </div>
              </Chapter>
            ),
          )}
        </div>
        <p className="story__caption">{story.caption}</p>
      </div>
    </section>
  );
}
