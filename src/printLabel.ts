import JsBarcode from "jsbarcode";
import { lineLabelForVariant } from "./units";
import type { Product, ProductVariant } from "./types";

const money = new Intl.NumberFormat("en-PK", {
  style: "currency",
  currency: "PKR",
  maximumFractionDigits: 0
});

function esc(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function barcodeSvgString(value: string): string {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  try {
    JsBarcode(svg, value, {
      format: "CODE128",
      width: 1.15,
      height: 36,
      displayValue: true,
      fontSize: 9,
      textMargin: 0,
      margin: 0
    });
  } catch {
    return `<p class="err">Invalid barcode for printing: ${esc(value)}</p>`;
  }
  return new XMLSerializer().serializeToString(svg);
}

/**
 * Prints a 2"×1" shelf label via the system print dialog (Tauri / browser).
 * Uses CODE128 when the variant barcode is set; otherwise a name + price tag only.
 */
export function printProductLabel(product: Product, variant: ProductVariant): void {
  const bc = variant.barcode?.trim();
  const barcodeBlock = bc
    ? `<div class="barcode-wrap">${barcodeSvgString(bc)}</div>`
    : `<p class="no-barcode">Add a barcode on this size/weight for a scannable code at checkout.</p>`;

  const html = `<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8" />
<style>
@page { size: 2in 1in; margin: 0.1in; }
* { box-sizing: border-box; }
html, body { margin: 0; padding: 0; }
body { -webkit-print-color-adjust: exact; print-color-adjust: exact; }
.label {
  width: 1.8in;
  min-height: 0.78in;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: space-between;
  text-align: center;
  font-family: system-ui, -apple-system, "Segoe UI", sans-serif;
  color: #111;
  padding: 0.02in 0.05in;
  gap: 0.04in;
}
.top { display: flex; flex-direction: column; gap: 0.04in; width: 100%; }
.category { font-size: 6.5pt; text-transform: uppercase; letter-spacing: 0.04em; color: #444; }
.name {
  font-size: 9.5pt;
  font-weight: 700;
  line-height: 1.1;
  max-height: 2.2em;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}
.item-weight { font-size: 7pt; color: #333; line-height: 1.1; }
.barcode-wrap { width: 100%; display: flex; justify-content: center; align-items: center; }
.barcode-wrap svg { max-width: 1.7in; height: auto; }
.no-barcode { font-size: 6.5pt; color: #555; margin: 0; line-height: 1.2; }
.err { color: #b42318; font-size: 6.5pt; margin: 0; }
.price { font-size: 11pt; font-weight: 800; }
</style>
</head>
<body>
  <div class="label">
    <div class="top">
      <div class="category">${esc(product.category)}</div>
      <div class="name">${esc(lineLabelForVariant(product, variant))}</div>
    </div>
    ${barcodeBlock}
    <div class="price">${esc(money.format(variant.price))} / ${esc(String(product.unit_type))}</div>
  </div>
</body>
</html>`;

  const iframe = document.createElement("iframe");
  iframe.setAttribute("title", "Product label");
  iframe.setAttribute("aria-hidden", "true");
  iframe.style.cssText =
    "position:fixed;right:0;bottom:0;width:0;height:0;visibility:hidden;border:0;pointer-events:none";
  document.body.appendChild(iframe);
  const doc = iframe.contentDocument!;
  const win = iframe.contentWindow!;

  let safety: number;
  function onAfter() {
    cleanup();
  }
  const cleanup = () => {
    window.clearTimeout(safety);
    win.removeEventListener("afterprint", onAfter);
    iframe.remove();
  };
  safety = window.setTimeout(cleanup, 120_000);
  win.addEventListener("afterprint", onAfter);

  doc.open();
  doc.write(html);
  doc.close();

  window.setTimeout(() => {
    try {
      win.focus();
      win.print();
    } catch {
      cleanup();
    }
  }, 50);
}
