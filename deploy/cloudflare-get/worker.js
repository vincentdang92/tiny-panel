// Zero-cost Cloudflare Worker acting as the branded installer gateway (`curl -fsSL https://get.<domain> | sudo sh`).
// Streams `install.sh` from GitHub Releases at the Cloudflare Edge while injecting configurable
// `UPSTREAM_REPO`, `MIRROR_BASE_URL`, and `WAITLIST_URL` without hardcoding anything inside the binary.

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const repo = (env.UPSTREAM_REPO || "vincentdang92/tiny-panel").trim();
    const mirror = (env.MIRROR_BASE_URL || "").trim();
    const waitlist = (env.WAITLIST_URL || "https://forms.gle/tinypanel-cloud-waitlist").trim();
    const selfInstallUrl = `${url.origin}/`;

    if (url.pathname === "/waitlist") {
      return Response.redirect(waitlist, 302);
    }
    if (url.pathname === "/github") {
      return Response.redirect(`https://github.com/${repo}`, 302);
    }
    if (url.pathname !== "/" && url.pathname !== "/install.sh") {
      return new Response("Not Found\n", { status: 404 });
    }

    const upstream = `https://github.com/${repo}/releases/latest/download/install.sh`;
    const cache = caches.default;
    const cacheKey = new Request(upstream, { method: "GET" });

    let resp = await cache.match(cacheKey);
    if (!resp) {
      resp = await fetch(upstream, {
        headers: { "User-Agent": "tinypanel-edge-gateway" },
      });
      if (!resp.ok) {
        return new Response("Failed to fetch installer from upstream\n", {
          status: 502,
        });
      }
      const cached = new Response(resp.body, {
        status: 200,
        headers: {
          "Content-Type": "text/x-shellscript; charset=utf-8",
          "Cache-Control": "public, max-age=300",
        },
      });
      ctx.waitUntil(cache.put(cacheKey, cached.clone()));
      resp = cached;
    }

    let script = await resp.text();
    script = script
      .replace(
        'REPO="${TINY_REPO:-vincentdang92/tiny-panel}"',
        `REPO="\${TINY_REPO:-${repo}}"`
      )
      .replace(
        'MIRROR_URL="${TINY_MIRROR_URL:-}"',
        `MIRROR_URL="\${TINY_MIRROR_URL:-${mirror}}"`
      )
      .replace(
        /INSTALL_URL="\$\{TINY_INSTALL_URL:-[^}]+\}"/,
        `INSTALL_URL="\${TINY_INSTALL_URL:-${selfInstallUrl}}"`
      );

    return new Response(script, {
      status: 200,
      headers: {
        "Content-Type": "text/x-shellscript; charset=utf-8",
        "Cache-Control": "public, max-age=300",
        "X-Content-Type-Options": "nosniff",
      },
    });
  },
};
