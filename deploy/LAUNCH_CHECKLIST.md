# TinyPanel Launch & Brand Cutover Checklist

Use this quick checklist before announcing TinyPanel on Reddit (`r/selfhosted`, `r/cursor`, `r/LocalLLaMA`), Hacker News, or Product Hunt.

---

## 1. GitHub Repository "About" & Social Preview Settings (Copy-Paste)

- **Description:**
  `The 5MB Rust Docker control panel & MCP server for $4 (1GB RAM) VPS. Deploy from Cursor/Claude/Antigravity to HTTPS via a 1-line Zero-SSH Magic URL.`
- **Topics (add up to 10):**
  `mcp`, `mcp-server`, `docker`, `self-hosted`, `rust`, `paas`, `coolify-alternative`, `vps`, `claude-code`, `devops`
- **Social Preview Banner:**
  Upload `docs/media/social-preview.png` (`1280×640`) at **GitHub Repo → Settings → General → Social preview → Edit**.
- **Launch Copywriting Kit:**
  Ready-to-paste drafts for Show HN, `r/selfhosted`, `r/cursor`/`r/ClaudeAI`/`r/n8n`, Vietnamese groups, and an Engineering FAQ live in `deploy/LAUNCH_POSTS.md`.

---

## 2. Record the 25-Second Hero GIF

Record a clean 1280x720 (or 16:9) screen capture and save it as `docs/media/demo.gif`:
1. Run `sudo tiny mcp-setup` on a fresh 1 GB VPS (or click **1-Click Zero-SSH** in TinyPanel AI Settings).
2. Paste the single-line Magic MCP URL into Cursor / Antigravity `mcp_config.json`.
3. Prompt the agent: *"Deploy this app to HTTPS and verify RAM usage"*.
4. Show the live green HTTPS site + TinyPanel Bento Dashboard sitting at **~5 MB RAM**.
5. Replace the placeholder comment in `README.md` with `![TinyPanel Magic MCP Demo](docs/media/demo.gif)`.

---

## 3. Swap Placeholder URLs When Your Brand Domain & Form Are Ready

1. **Google Form Waitlist:** Replace `https://forms.gle/tinypanel-cloud-waitlist` in:
   - `ui/src/config.ts` (`BRAND.cloudWaitlistUrl`)
   - `deploy/cloudflare-get/wrangler.toml` (`WAITLIST_URL`)
   - `README.md` and `README.vi.md`
2. **GitHub Organization Transfer (e.g. `tinypanel/tiny-panel`):** Update:
   - `ui/src/config.ts` (`BRAND`)
   - `installer/install.sh` (`REPO`), `scripts/test-public-link.sh`, `deploy/cloudflare-get/wrangler.toml` (`UPSTREAM_REPO`)
   - `README.md` and `README.vi.md`
3. **Branded Edge Installer (`curl -fsSL https://get.<your-domain> | sudo sh`):**
   - Buy your short domain on Cloudflare Registrar (~$10–$15/yr).
   - Edit `routes` in `deploy/cloudflare-get/wrangler.toml` and deploy with `npx wrangler deploy`.
   - Point install snippets in `README.md` / `README.vi.md` to `https://get.<your-domain>`.
4. **Sponsor Links:** Add your GitHub Sponsors / Ko-fi / VietQR links in `ui/src/config.ts` (`BRAND.sponsorUrl`), `README.md`, and `README.vi.md`.
