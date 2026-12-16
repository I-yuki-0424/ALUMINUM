// The rendering container's part of render.sh: every /in/*.mmd -> /out/*.svg (and .png with PNG=1), all in one browser (mmdc starts one per file). /c = the installed mermaid-cli.
import fs from 'node:fs';
import { createRequire } from 'node:module';
const cli = createRequire('/c/node_modules/@mermaid-js/mermaid-cli/package.json');
const { renderMermaid } = await import('/c/node_modules/@mermaid-js/mermaid-cli/src/index.js');
const puppeteer = (await import(cli.resolve('puppeteer'))).default;
const chrome = fs.globSync('/ms-playwright/chromium-*/chrome-linux*/chrome')[0];
const browser = await puppeteer.launch({ executablePath: chrome, args: ['--no-sandbox'] });
const mermaidConfig = JSON.parse(fs.readFileSync('/in/mermaid.json', 'utf8'));
let bad = 0;
for (const f of fs.readdirSync('/in').filter((x) => x.endsWith('.mmd'))) {
    const name = f.slice(0, -4), text = fs.readFileSync(`/in/${f}`, 'utf8');
    try {
        for (const kind of process.env.PNG ? ['svg', 'png'] : ['svg']) {
            const { data } = await renderMermaid(browser, text, kind, { viewport: { width: 1900, height: 1200, deviceScaleFactor: 1 }, backgroundColor: 'white', mermaidConfig });
            fs.writeFileSync(`/out/${name}.${kind}`, data);
        }
    } catch (e) { bad++; console.error(`FAILED ${name}: ${e.message || e}`); }
}
await browser.close();
process.exit(bad ? 1 : 0);
