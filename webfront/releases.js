// Renders downloads and release notes from the signed release index. Every
// value from the index reaches the page through textContent, and a link is
// rendered only for an unauthenticated https://github.com/ URL. Copy comes
// from language.js; the release notes themselves stay as published.
(function () {
  "use strict";

  const language = window.GitLamaLanguage;
  const t = (key, values) => (language ? language.t(key, values) : key);

  const status = document.getElementById("release-status");
  const downloads = document.getElementById("download-grid");
  const releaseBar = document.getElementById("release-bar");
  const latestNotes = document.getElementById("latest-notes");
  const releaseList = document.getElementById("release-list");

  const formats = { macos: ["dmg"], windows: ["msi"], linux: ["AppImage", "deb", "rpm", "pkg.tar.zst", "tar.gz"] };
  const platforms = {
    macos: { label: "macOS", icon: "apple" },
    windows: { label: "Windows", icon: "windows" },
    linux: { label: "Linux", icon: "linux" },
  };
  const packages = {
    dmg: { icons: ["apple"] },
    msi: { icons: ["windows"] },
    AppImage: { icons: ["appimage"] },
    deb: { icons: ["debian", "ubuntu"] },
    rpm: { icons: ["fedora"] },
    "pkg.tar.zst": { icons: ["arch"] },
    "tar.gz": { icons: ["archive"] },
  };

  function validAsset(a) {
    if (!a || typeof a !== "object" || !Object.hasOwn(formats, a.platform)
        || !formats[a.platform].includes(a.format) || typeof a.url !== "string") return false;
    try {
      const u = new URL(a.url);
      return u.protocol === "https:" && !u.username && !u.password && u.hostname==="github.com";
    } catch (_) {
      return false;
    }
  }

  // Exactly one package per format in `formats` (packaging/targets.json).
  function completeAssets(assets) {
    const expected = Object.entries(formats).flatMap(([platform, list]) => list.map((format) => `${platform}/${format}`));
    const found = assets.map((a) => `${a.platform}/${a.format}`);
    return found.length === expected.length && expected.every((key) => found.filter((f) => f === key).length === 1);
  }

  function valid(d) {
    return d && d.schema_version === 1 && d.product === "GitLama" && d.latest
      && Array.isArray(d.latest.assets) && d.latest.assets.every(validAsset)
      && completeAssets(d.latest.assets)
      && Array.isArray(d.releases) && d.releases.length > 0 && d.releases.length <= 10;
  }

  function element(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function icon(path) {
    const node = element("span", "icon");
    node.style.setProperty("--icon", `url(${path})`);
    node.setAttribute("aria-hidden", "true");
    return node;
  }

  function megabytes(bytes) {
    return `${(bytes / 1048576).toFixed(1)} MB`;
  }

  // The visitor's desktop platform, or null on phones, tablets and unknowns.
  function detectPlatform() {
    const agent = navigator.userAgent || "";
    const name = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    if (/android|iphone|ipad|ipod/i.test(agent)) return null;
    if (/mac/i.test(name)) return navigator.maxTouchPoints > 1 ? null : "macos";
    if (/win/i.test(name)) return "windows";
    if (/linux|x11/i.test(name)) return "linux";
    return null;
  }

  // Browsers on some distributions name it; otherwise AppImage runs anywhere.
  function suggestedFormat(platform) {
    if (platform !== "linux") return formats[platform][0];
    const agent = navigator.userAgent || "";
    if (/ubuntu|debian|mint/i.test(agent)) return "deb";
    if (/fedora|red hat|suse/i.test(agent)) return "rpm";
    if (/arch|manjaro|endeavour/i.test(agent)) return "pkg.tar.zst";
    return "AppImage";
  }

  function copyText(button, label, value) {
    const restore = () => { button.textContent = label; };
    const done = (text) => { button.textContent = text; setTimeout(restore, 1600); };
    if (!navigator.clipboard) { window.prompt(label, value); return; }
    navigator.clipboard.writeText(value).then(() => done(t("release.copied")), () => done(t("release.copyFailed")));
  }

  // The shell command that installs a downloaded Linux package from the
  // download folder; only for file names made of safe characters.
  const installCommands = {
    "pkg.tar.zst": (file) => `sudo pacman -U ./${file}`,
    deb: (file) => `sudo apt install ./${file}`,
    rpm: (file) => `sudo dnf install ./${file}`,
    AppImage: (file) => `chmod +x ${file} && ./${file}`,
    "tar.gz": (file) => `tar -xzf ${file}`,
  };

  function installCommand(asset) {
    const command = installCommands[asset.format];
    if (!command || typeof asset.file !== "string" || !/^[A-Za-z0-9][A-Za-z0-9._+-]*$/.test(asset.file)) return null;
    return command(asset.file);
  }

  function commandRow(asset) {
    const command = installCommand(asset);
    if (!command) return null;
    const row = element("span", "asset-command");
    const code = element("code", "", command);
    const copy = element("button", "sha", t("release.copy"));
    copy.type = "button";
    copy.setAttribute("aria-label", t("release.copyCommand", { file: asset.file }));
    copy.addEventListener("click", () => copyText(copy, t("release.copy"), command));
    row.append(code, copy);
    return row;
  }

  function assetRow(asset, suggested) {
    const kind = packages[asset.format];
    const row = element("li", suggested ? "asset suggested" : "asset");
    const icons = element("span", "asset-icons");
    kind.icons.forEach((name) => icons.append(icon(`assets/platform/${name}.svg`)));
    const text = element("span");
    const name = element("a", "asset-name", t(`package.${asset.format}`));
    name.href = asset.url;
    name.rel = "noopener";
    name.setAttribute("aria-label", t("release.downloadFile", { file: asset.file }));
    text.append(name, element("span", "asset-hint", t(`package.${asset.format}.hint`)));
    const meta = element("span", "asset-meta",
      `.${asset.format} · ${asset.architecture} · ${megabytes(asset.bytes)}`);
    const tail = element("span", "asset-tail");
    if (/^[0-9a-f]{64}$/.test(asset.sha256)) {
      const sha = element("button", "sha", "SHA-256");
      sha.type = "button";
      sha.title = asset.sha256;
      sha.setAttribute("aria-label", t("release.copyChecksum", { file: asset.file }));
      sha.addEventListener("click", () => copyText(sha, "SHA-256", asset.sha256));
      tail.append(sha);
    }
    const get = element("span", "asset-get");
    get.append(icon("assets/icons/download.svg"));
    tail.append(get);
    row.append(icons, text, meta, tail);
    const command = commandRow(asset);
    if (command) row.append(command);
    return row;
  }

  function renderDownloads(r) {
    if (!status || !downloads) return;
    const detected = detectPlatform();
    status.hidden = true;

    if (releaseBar) {
      const notes = element("a", "", t("release.notes"));
      notes.href = "releases.html";
      releaseBar.replaceChildren(element("span", "chip head plain", r.version),
        element("span", "", t("release.build", { build: r.build, channel: r.channel })), notes);
      releaseBar.hidden = false;
    }

    downloads.hidden = false;
    downloads.textContent = "";
    for (const platform of ["macos", "windows", "linux"]) {
      const assets = r.assets.filter((a) => a.platform === platform);
      const card = element("article", "platform");
      card.dataset.platform = platform;
      const head = element("div", "platform-head");
      const mark = element("span", "platform-mark");
      mark.append(icon(`assets/platform/${platforms[platform].icon}.svg`));
      const title = element("div");
      title.append(element("h3", "", platforms[platform].label), element("p", "", assets[0].minimum_system));
      head.append(mark, title);
      if (platform === detected) head.append(element("span", "chip plain", t("release.yourSystem")));
      const list = element("ul", "assets");
      const suggested = platform === detected ? suggestedFormat(platform) : null;
      formats[platform].forEach((format) => {
        const asset = assets.find((a) => a.format === format);
        if (asset) list.append(assetRow(asset, format === suggested));
      });
      card.append(head, list);
      downloads.append(card);
    }

    const label = t("release.label", { version: r.version, build: r.build });
    const headerRelease = document.getElementById("header-release");
    if (headerRelease) headerRelease.textContent = r.version;
    const heroRelease = document.getElementById("hero-release");
    if (heroRelease) heroRelease.textContent = label;
    const heroDownload = document.getElementById("hero-download");
    if (heroDownload && detected) {
      heroDownload.lastElementChild.textContent = t("release.downloadFor", { platform: platforms[detected].label });
    }

    if (latestNotes && Array.isArray(r.notes) && r.notes.length) {
      const list = element("ul");
      r.notes.slice(0, 3).forEach((note) => list.append(element("li", "", note)));
      const more = element("a", "", r.notes.length > 3
        ? t("release.allChanges", { count: r.notes.length }) : t("release.notes"));
      more.href = "releases.html";
      latestNotes.replaceChildren(element("h3", "", t("release.changedIn", { version: r.version })), list, more);
      latestNotes.hidden = false;
    }
  }

  function renderNotes(releases) {
    if (!releaseList) return;
    releaseList.textContent = "";
    for (const r of releases) {
      const record = element("article", "release-record");
      record.append(element("h2", "", t("release.label", { version: r.version, build: r.build })),
        element("p", "", `${r.channel} · ${r.tag}`));
      if (Array.isArray(r.notes) && r.notes.length) {
        const list = element("ul");
        r.notes.forEach((note) => list.append(element("li", "", note)));
        record.append(list);
      }
      const order = ["dmg", "msi", "AppImage", "deb", "rpm", "pkg.tar.zst", "tar.gz"];
      const assets = Array.isArray(r.assets) ? r.assets.filter(validAsset) : [];
      assets.sort((a, b) => order.indexOf(a.format) - order.indexOf(b.format));
      if (assets.length) {
        const links = element("div", "formats");
        assets.forEach((asset) => {
          const anchor = element("a", "", `${platforms[asset.platform].label} .${asset.format}`);
          anchor.href = asset.url;
          anchor.rel = "noopener";
          links.append(anchor);
        });
        record.append(links);
      }
      releaseList.append(record);
    }
  }

  fetch("_data/releases.json", { cache: "no-store" })
    .then((response) => {
      if (!response.ok) throw new Error("unavailable");
      return response.json();
    })
    .then((data) => {
      if (!valid(data)) throw new Error("invalid");
      const render = () => {
        renderDownloads(data.latest);
        renderNotes(data.releases);
      };
      render();
      if (language) language.onChange(render);
    })
    .catch(() => {
      if (!releaseList) return;
      const none = () => { releaseList.textContent = t("release.none"); };
      none();
      if (language) language.onChange(none);
    });
})();
