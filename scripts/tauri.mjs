// Runs the Tauri CLI with NO_STRIP=true on every platform. linuxdeploy's
// bundled strip cannot read newer ELF sections and fails AppImage builds;
// the inline `NO_STRIP=true tauri` form only works in POSIX shells, so it
// broke the Windows release build. A value already in the environment wins.
// After a successful `build`, the installers are copied to Nextcloud.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

// The updater signing key, where this PC keeps one; a bundled build without it fails at signing.
const keyDir = join(homedir(), "Nextcloud", "Projects", "simple-mail", "update-signing");
const signing = existsSync(join(keyDir, "simple-mail-updater.key"))
  ? {
      TAURI_SIGNING_PRIVATE_KEY: join(keyDir, "simple-mail-updater.key"),
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD: readFileSync(join(keyDir, "simple-mail-updater.password"), "utf8").trim(),
    }
  : {};

// The Google sign-in registration, compiled into the program; never printed.
const googleFile = join(homedir(), "Nextcloud", "Projects", "simple-mail", "google-oauth", "google-oauth-client.json");
const google = {};
if (existsSync(googleFile)) {
  const { clientId, clientSecret } = JSON.parse(readFileSync(googleFile, "utf8"));
  if (clientId) Object.assign(google, { GOOGLE_OAUTH_CLIENT_ID: clientId, GOOGLE_OAUTH_CLIENT_SECRET: clientSecret ?? "" });
}

const result = spawnSync("tauri", process.argv.slice(2), {
  stdio: "inherit",
  env: { NO_STRIP: "true", ...signing, ...google, ...process.env },
  shell: process.platform === "win32",
});
if (result.error) {
  console.error(result.error);
  process.exit(1);
}
if (result.status === 0 && process.argv[2] === "build" && !process.argv.includes("--no-bundle")) {
  collectInstallers(join("src-tauri", "target", "release", "bundle"));
}
process.exit(result.status ?? 1);

// Copies this version's NSIS setup to Nextcloud\Projects\Installers and deletes
// every other simple-mail installer there; other products' files are never touched.
function collectInstallers(bundleDir, home = homedir(), platform = process.platform) {
  const projects = join(home, "Nextcloud", "Projects");
  if (platform !== "win32" || !existsSync(projects)) {
    console.log("Installers not copied: not Windows, or Nextcloud\\Projects is absent.");
    return;
  }
  const { version } = JSON.parse(readFileSync("package.json", "utf8"));
  const target = join(projects, "Installers");
  mkdirSync(target, { recursive: true });
  const files = [join("nsis", `simple-mail_${version}_x64-setup.exe`)];
  const names = files.map((f) => f.split(/[\\/]/).pop());
  // Copy first: a missing bundle throws here and leaves the older installers in place.
  files.forEach((file, i) => {
    copyFileSync(join(bundleDir, file), join(target, names[i]));
    console.log(`Copied ${names[i]} to ${target}`);
  });
  for (const old of readdirSync(target)) {
    if (/^simple-mail_.+\.(exe|msi)$/i.test(old) && !names.includes(old)) {
      rmSync(join(target, old));
      console.log(`Removed ${old}`);
    }
  }
}
