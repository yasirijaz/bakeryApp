import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import dotenv from "dotenv";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(__dirname, "..");
dotenv.config({ path: path.join(root, ".env") });

/**
 * Tauri 2 signing (see also publish.ps1):
 *   TAURI_SIGNING_PRIVATE_KEY, TAURI_SIGNING_PRIVATE_KEY_PASSWORD
 * Aliases (your other project): TAURI_KEY_PASSWORD → password for encrypted key
 */
const KEY_CANDIDATES = [
  path.join(root, "src-tauri", "bakerypos.key"),
  path.join(root, ".tauri", "bakerypos.key")
];

function run(cmd, args, useShell = false, extraEnv = {}) {
  const r = spawnSync(cmd, args, {
    stdio: "inherit",
    shell: useShell,
    cwd: root,
    env: { ...process.env, ...extraEnv }
  });
  return r.status ?? 1;
}

function loadTauriSigningEnv() {
  const keyPath = KEY_CANDIDATES.find((p) => fs.existsSync(p));
  if (!keyPath) {
    console.error(
      "\nMissing minisign private key. Add one of:\n" +
        "  " +
        KEY_CANDIDATES.join("\n  ") +
        "\n\nGenerate (from repo root; use --write-keys on Windows, not -w after --):\n" +
        "  $env:CI='true'; npx tauri signer generate --write-keys src-tauri/bakerypos.key -f\n" +
        "Then put the public key string in src-tauri/tauri.conf.json → plugins.updater.pubkey\n"
    );
    process.exit(1);
  }
  const privateKey = fs.readFileSync(keyPath, "utf8").trim();
  const password =
    process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ||
    process.env.TAURI_KEY_PASSWORD ||
    "";
  return {
    TAURI_SIGNING_PRIVATE_KEY: privateKey,
    ...(password ? { TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password } : {})
  };
}

/**
 * Tauri 2 in-app update manifest (served as latest.json in the release).
 * Prefers a signed NSIS .zip if present; otherwise the NSIS .exe + .sig in bundle/nsis.
 * @param {string} repo owner/repo
 * @param {string} version e.g. 0.1.0
 * @param {string} installerFile absolute or relative path to the NSIS .zip for updates, or .exe
 * @param {string} ext ".nsis.zip" or ".exe"
 */
function writeUpdaterManifest(repo, version, installerFile) {
  const abs = path.isAbsolute(installerFile) ? installerFile : path.join(root, installerFile);
  const baseName = path.basename(abs);
  const dir = path.dirname(abs);
  const sigFile = path.join(dir, `${baseName}.sig`);
  if (!fs.existsSync(sigFile)) {
    console.error(`Missing signature file: ${sigFile} (build with a valid minisign private key).`);
    process.exit(1);
  }
  const signature = fs.readFileSync(sigFile, "utf8").trim();
  const tag = `v${version}`;
  const url = `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(
    baseName
  )}`;
  const manifest = {
    version,
    notes: `Bakery POS ${tag}`,
    pub_date: new Date().toISOString(),
    platforms: {
      "windows-x86_64": {
        signature,
        url
      }
    }
  };
  const outDir = path.join(root, "releases");
  fs.mkdirSync(outDir, { recursive: true });
  const outPath = path.join(outDir, "latest.json");
  fs.writeFileSync(outPath, JSON.stringify(manifest, null, 2) + "\n");
  console.log(`\nUpdater manifest: ${path.relative(root, outPath)}`);
  return outPath;
}

function repoFromPackageJson() {
  try {
    const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
    const url =
      typeof pkg.repository === "string"
        ? pkg.repository
        : pkg.repository && typeof pkg.repository === "object"
          ? pkg.repository.url
          : null;
    if (!url || typeof url !== "string") {
      return null;
    }
    const m = url.trim().match(/github\.com[:/]([^/]+)\/([^/.]+?)(?:\.git)?\/?$/i);
    return m ? `${m[1]}/${m[2]}` : null;
  } catch {
    return null;
  }
}

function resolveGithubRepo() {
  const fromEnv = process.env.GITHUB_REPOSITORY?.trim();
  if (fromEnv && fromEnv.includes("/")) {
    return fromEnv.replace(/^\/+|\/+$/g, "");
  }
  const fromPkg = repoFromPackageJson();
  if (fromPkg) {
    return fromPkg;
  }
  const r = spawnSync("git", ["remote", "get-url", "origin"], {
    encoding: "utf8",
    cwd: root
  });
  if (r.status !== 0 || !r.stdout) {
    return null;
  }
  const url = r.stdout.trim();
  const m = url.match(/github\.com[:/]([^/]+)\/([^/.]+?)(?:\.git)?/i);
  if (m) {
    return `${m[1]}/${m[2]}`;
  }
  return null;
}

function releaseRemoteUrl(ownerRepo) {
  const [o, n] = ownerRepo.split("/");
  if (!o || !n) {
    return null;
  }
  return `https://github.com/${o}/${n}.git`;
}

function tagExists(tag) {
  const r = spawnSync("git", ["rev-parse", tag], { cwd: root, stdio: "pipe" });
  return r.status === 0;
}

function listFiles(dir) {
  if (!fs.existsSync(dir)) {
    return [];
  }
  return fs.readdirSync(dir);
}

function main() {
  const signingEnv = loadTauriSigningEnv();
  const useShell = process.platform === "win32";
  if (run("npm", ["run", "release:tauri"], useShell, signingEnv) !== 0) {
    process.exit(1);
  }

  const ghVersion = spawnSync("gh", ["--version"], { stdio: "pipe", cwd: root });
  if (ghVersion.status !== 0) {
    console.error("\nInstall GitHub CLI: https://cli.github.com/\nThen run: gh auth login\n");
    process.exit(1);
  }
  if (run("gh", ["auth", "status"]) !== 0) {
    process.exit(1);
  }

  const repo = resolveGithubRepo();
  if (!repo) {
    console.error(
      "\nCould not detect GitHub repo. Set in package.json → repository, or GITHUB_REPOSITORY=owner/repo\n"
    );
    process.exit(1);
  }
  console.log(`\nRelease repository: ${repo}\n`);

  const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
  const version = pkg.version;
  const tag = `v${version}`;

  const msiDir = path.join(root, "src-tauri", "target", "release", "bundle", "msi");
  if (!fs.existsSync(msiDir)) {
    console.error(`\nError: MSI folder not found: ${msiDir}`);
    process.exit(1);
  }
  const msis = listFiles(msiDir).filter((f) => f.endsWith(".msi"));
  if (msis.length === 0) {
    console.error(`\nError: No .msi in ${msiDir}`);
    process.exit(1);
  }
  const sortedMsi = [...msis].sort();
  const msiName = sortedMsi[sortedMsi.length - 1];
  const msiPath = path.join(msiDir, msiName);
  const outDir = path.join(root, "releases");
  fs.mkdirSync(outDir, { recursive: true });
  const destMsi = path.join(outDir, `bakery-pos-${version}-x64.msi`);
  fs.copyFileSync(msiPath, destMsi);
  console.log(`\nInstaller (copy): ${path.relative(root, destMsi)}`);

  const nsisDir = path.join(root, "src-tauri", "target", "release", "bundle", "nsis");
  const zips = listFiles(nsisDir).filter((f) => f.endsWith(".nsis.zip"));
  const exes = listFiles(nsisDir).filter((f) => f.endsWith(".exe") && !f.endsWith(".sig"));
  let updateInstallerPath = null;
  if (zips.length > 0) {
    const sz = [...zips].sort();
    const z = path.join(nsisDir, sz[sz.length - 1]);
    if (fs.existsSync(`${z}.sig`)) {
      updateInstallerPath = z;
    }
  }
  if (!updateInstallerPath && exes.length > 0) {
    const se = [...exes].sort();
    const e = path.join(nsisDir, se[se.length - 1]);
    if (fs.existsSync(`${e}.sig`)) {
      updateInstallerPath = e;
    }
  }

  let latestJsonPath = null;
  if (updateInstallerPath) {
    latestJsonPath = writeUpdaterManifest(repo, version, updateInstallerPath);
  } else {
    console.warn(
      "\nNo signed NSIS bundle (*.nsis.zip or *setup*.exe with .sig) in bundle/nsis — " +
        "in-app update manifest was not generated. " +
        "Build with `bundle.createUpdaterArtifacts` and a minisign private key."
    );
  }

  const gitCheck = spawnSync("git", ["rev-parse", "--is-inside-work-tree"], { cwd: root, stdio: "pipe" });
  if (gitCheck.status !== 0) {
    console.error("\nNot a git repository.");
    process.exit(1);
  }

  if (!tagExists(tag)) {
    if (run("git", ["tag", "-a", tag, "-m", `Release ${tag}`]) !== 0) {
      process.exit(1);
    }
  } else {
    console.log(`\nTag ${tag} already exists locally; using it.`);
  }

  const pushUrl = releaseRemoteUrl(repo);
  if (!pushUrl) {
    console.error("\nInvalid repo slug for push.");
    process.exit(1);
  }
  console.log(`\nPushing tag ${tag} to ${repo} ...`);
  if (run("git", ["push", pushUrl, tag]) !== 0) {
    console.error(
      `\nFailed to push tag ${tag} to ${repo}. Ensure the repo exists, you have push access, ` +
        "and the default branch is on GitHub (push main first for an empty repo).\n"
    );
    process.exit(1);
  }

  const assetPaths = [path.resolve(destMsi)];
  if (latestJsonPath && fs.existsSync(latestJsonPath)) {
    assetPaths.push(path.resolve(latestJsonPath));
  }
  if (fs.existsSync(nsisDir)) {
    for (const f of listFiles(nsisDir)) {
      if (
        f.endsWith(".nsis.zip") ||
        f.endsWith(".nsis.zip.sig") ||
        f.endsWith(".exe") ||
        f.endsWith(".exe.sig")
      ) {
        assetPaths.push(path.join(nsisDir, f));
      }
    }
  }
  const msiSigs = listFiles(msiDir).filter((f) => f.endsWith(".msi.sig"));
  for (const f of msiSigs) {
    assetPaths.push(path.join(msiDir, f));
  }

  const createArgs = [
    "release",
    "create",
    tag,
    ...assetPaths,
    "--repo",
    repo,
    "--title",
    `Bakery POS ${tag}`,
    "--generate-notes"
  ];

  let code = run("gh", createArgs);
  if (code !== 0) {
    console.log("\nTrying upload (release may already exist)...");
    for (const p of assetPaths) {
      code = run("gh", ["release", "upload", tag, p, "--clobber", "--repo", repo]);
      if (code !== 0) {
        break;
      }
    }
  }

  if (code !== 0) {
    process.exit(1);
  }

  console.log(`\nDone: https://github.com/${repo}/releases/tag/${encodeURIComponent(tag)}`);
}

main();
