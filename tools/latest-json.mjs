// Reúne os pacotes em uma pasta e escreve o latest.json, que o aplicativo consulta para
// saber se há versão nova. Uso: latest-json.mjs <pacotes> <saída>
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

const [source, target] = process.argv.slice(2);
const { version } = JSON.parse(readFileSync("apps/desktop/src-tauri/tauri.conf.json", "utf8"));
const files = readdirSync(source, { recursive: true }).map((file) => join(source, file));
mkdirSync(target, { recursive: true });

/** Copia o único pacote com essa extensão e devolve o nome publicado. */
const publish = (extension, name = basename) => {
  const found = files.filter((file) => file.endsWith(extension));
  if (found.length !== 1) throw new Error(`esperava um arquivo ${extension}, achei ${found.length}`);
  const published = name(found[0]);
  copyFileSync(found[0], join(target, published));
  return { file: found[0], published };
};
const signed = ({ file, published }) => {
  if (!existsSync(`${file}.sig`)) throw new Error(`falta a assinatura de ${file}`);
  return {
    signature: readFileSync(`${file}.sig`, "utf8").trim(),
    url: `https://github.com/ranieryfialho/musie/releases/download/v${version}/${published}`,
  };
};

publish(".AppImage");
publish(".dmg");
const platforms = {
  "windows-x86_64-nsis": signed(publish(".exe")),
  "linux-x86_64-deb": signed(publish(".deb")),
  "darwin-aarch64-app": signed(publish(".app.tar.gz", () => `musie_${version}_aarch64.app.tar.gz`)),
};
const latest = { version, pub_date: new Date().toISOString(), platforms };
writeFileSync(join(target, "latest.json"), JSON.stringify(latest, null, 2));
