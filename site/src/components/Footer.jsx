import { footer } from "../content.js";

export default function Footer() {
  return (
    <footer className="footer">
      <div className="wrap footer__inner">
        <div>
          <a className="lockup" href={footer.studio.href}>
            <img src="/brand/summyt-mark.svg" alt="" width="36" height="32" />
            <span>
              <span className="lockup__name">summyt</span>
              <span className="lockup__line">{footer.tagline}</span>
            </span>
          </a>
          <p className="footer__line">Anathema is a summyt project. {footer.line}</p>
        </div>
        <nav className="footer__links" aria-label="Footer">
          {footer.links.map((l) => (
            <a key={l.label} href={l.href}>
              {l.label}
            </a>
          ))}
          <a href={footer.studio.href}>{footer.studio.label}</a>
        </nav>
      </div>
    </footer>
  );
}
