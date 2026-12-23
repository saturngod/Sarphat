# Sarphat website

Static, dependency-free site for **စာဖတ် (Sarphat)** — EPUB-to-audio reader with MP3 export.
Plain HTML/CSS/JS: no build step, no webfonts, no framework. Total initial load is
`index.html` + `style.css` + `script.js` + the 512px hero icon (~13 KB WebP).

## Files

| File | Purpose |
|---|---|
| `index.html` | The page. SEO meta, Open Graph / Twitter cards, JSON-LD (`SoftwareApplication` + `FAQPage`). |
| `style.css` | All styles. System font stack (incl. Noto Sans Myanmar / Padauk) — zero font downloads. |
| `script.js` | Progressive enhancement: mobile nav, OS-aware download highlight. Page works without it. |
| `og-image.png` | Social sharing image, 1200×630. Source: `og-image.svg` (uses `icon.png`). |
| `icon-512.webp`, `apple-touch-icon.png`, `favicon-32.png`, `android-chrome-192.png` | Icons resized from `icon.png`. |
| `site.webmanifest`, `robots.txt`, `sitemap.xml`, `404.html` | PWA/SEO plumbing. |
| `_headers` | Cache rules for Netlify / Cloudflare Pages. |

## Before going live — set your domain

The site currently uses the placeholder domain `sarphat.app`. Replace it everywhere
(Open Graph and canonical URLs must be absolute):

```bash
grep -rl 'sarphat\.app' .   # index.html, robots.txt, sitemap.xml
# sed -i '' 's/sarphat\.app/YOUR-DOMAIN/g' index.html robots.txt sitemap.xml
```

## Deploy (pick one — all serve this folder as-is)

```bash
# GitHub Pages: push, then Settings → Pages → deploy from branch, folder /website
# Netlify:      drag this folder in, or `netlify deploy --dir=website --prod`
# Cloudflare:   Pages → upload this folder (or connect the repo, build output = website)
# Any server:   copy this folder to your web root; make sure .html is cached briefly
#               and static assets long (see _headers for the values we suggest).
```

## Regenerating images

```bash
# Icons (from the 1024px icon.png)
magick icon.png -resize 512x512 -define webp:lossless=false icon-512.webp
magick icon.png -resize 180x180 -strip -depth 8 -define png:compression-level=9 apple-touch-icon.png
magick icon.png -resize 32x32  favicon-32.png
magick icon.png -resize 192x192 -strip -depth 8 -define png:compression-level=9 android-chrome-192.png

# OG image (edit og-image.svg first if text changes)
rsvg-convert -w 1200 -h 630 og-image.svg -o og-image.png
magick og-image.png -strip -depth 8 -define png:compression-level=9 og-image.png
```

## Preview locally

```bash
python3 -m http.server 8000   # then open http://localhost:8000
```

Upload the folder, requests `/` index, and remember to submit `sitemap.xml`
in Google Search Console after setting the real domain.
