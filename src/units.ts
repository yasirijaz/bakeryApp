import type { Product, ProductVariant } from "./types";

/** Product & inventory unit codes stored in the database. */
export const PRODUCT_UNIT_OPTIONS: ReadonlyArray<{ value: string; label: string }> = [
  { value: "unit", label: "Unit (each)" },
  { value: "g", label: "Gram (g)" },
  { value: "kg", label: "Kilogram (kg)" },
  { value: "lb", label: "Pound (lb)" }
];

/**
 * Default quantity when a line is added to the sales cart.
 * The POS always counts whole items (1, 2, 3…); each row is one size/weight variant.
 */
export function defaultCartQuantity(_unitType: string): number {
  return 1;
}

export function cartQuantityStep(_unitType: string): string {
  return "1";
}

/** Step for +/- in the cart (not the HTML input step attribute). */
export function cartQuantityDelta(_unitType: string): number {
  return 1;
}

/** Minimum sellable / cart quantity in the POS (whole units only). */
export function minCartQuantity(_unitType: string): number {
  return 1;
}

export const RAW_MATERIAL_UNIT_OPTIONS: ReadonlyArray<{ value: string; label: string }> = [
  ...PRODUCT_UNIT_OPTIONS,
  { value: "liter", label: "Liter" }
];

function roundDisplayWeight(n: number): string {
  if (Number.isInteger(n)) {
    return String(n);
  }
  const x = Math.round(n * 1000) / 1000;
  return x % 1 === 0 ? String(Math.round(x)) : String(x);
}

/** Short label for a variant’s weight in the product’s unit (e.g. "1 lb", "500 g"). */
export function formatVariantWeightCaption(unitType: string, weight: number | null | undefined): string | null {
  const w = weight;
  if (w == null || !Number.isFinite(w) || w <= 0) {
    return null;
  }
  if (unitType === "unit" || unitType === "g") {
    return `${roundDisplayWeight(w)} g`;
  }
  if (unitType === "kg") {
    return `${roundDisplayWeight(w)} kg`;
  }
  if (unitType === "lb") {
    return `${roundDisplayWeight(w)} lb`;
  }
  return `${roundDisplayWeight(w)} ${unitType}`;
}

/** Full line label: "Chocolate cake — 1 lb" */
export function lineLabelForVariant(product: Product, v: ProductVariant): string {
  const cap = formatVariantWeightCaption(product.unit_type, v.weight);
  if (!cap) {
    return product.name;
  }
  return `${product.name} — ${cap}`;
}

/** Total weight for a cart line when the variant has a defined weight. */
export function formatLineVariantWeightTotal(
  unitType: string,
  weightPerItem: number | null | undefined,
  quantity: number
): string | null {
  const w = weightPerItem;
  if (w == null || !Number.isFinite(w) || w <= 0 || !Number.isFinite(quantity) || quantity <= 0) {
    return null;
  }
  const total = w * quantity;
  if (unitType === "unit" || unitType === "g") {
    return `${roundDisplayWeight(total)} g total`;
  }
  if (unitType === "kg") {
    return `${roundDisplayWeight(total)} kg total`;
  }
  if (unitType === "lb") {
    return `${roundDisplayWeight(total)} lb total`;
  }
  return `${roundDisplayWeight(total)} ${unitType} total`;
}

export function activeVariants(product: Product): ProductVariant[] {
  return product.variants.filter((v) => v.active);
}

/** Options for stock-in / waste: one entry per sellable variant. */
export function flatProductVariantOptions(products: Product[]): Array<{ id: string; label: string }> {
  const out: Array<{ id: string; label: string }> = [];
  for (const p of products) {
    for (const v of activeVariants(p)) {
      out.push({ id: v.id, label: lineLabelForVariant(p, v) });
    }
  }
  return out;
}

export function countLowStockVariants(products: Product[]): number {
  let n = 0;
  for (const p of products) {
    for (const v of p.variants) {
      if (v.active && v.stock <= v.low_stock) {
        n++;
      }
    }
  }
  return n;
}

export function sumProductInventoryValue(products: Product[]): number {
  let sum = 0;
  for (const p of products) {
    for (const v of p.variants) {
      if (v.active) {
        sum += v.cost * v.stock;
      }
    }
  }
  return sum;
}

/** Same key ⇒ same POS section (e.g. all "1 lb" options together). */
export function posCatalogWeightGroupKey(product: Product, v: ProductVariant): string {
  const u = product.unit_type;
  const w = v.weight;
  if (w == null || !Number.isFinite(w) || w <= 0) {
    return `none:${u}`;
  }
  return `${u}:${w}`;
}

/** Section heading for the POS catalog (e.g. "1 lb", "500 g"). */
export function posCatalogSectionTitle(product: Product, v: ProductVariant): string {
  const cap = formatVariantWeightCaption(product.unit_type, v.weight);
  if (cap) {
    return cap;
  }
  const u = product.unit_type;
  if (u === "lb") {
    return "Other sizes (lb)";
  }
  if (u === "kg") {
    return "Other sizes (kg)";
  }
  if (u === "g" || u === "unit") {
    return "Other sizes (g / each)";
  }
  return `Other sizes (${u})`;
}

const POS_UNIT_RANK: Record<string, number> = { lb: 0, kg: 1, g: 2, unit: 3 };

/** Order sections: lb → kg → g → unit → other, then by numeric weight ascending. */
export function posCatalogGroupSortKey(product: Product, v: ProductVariant): number {
  const ur = POS_UNIT_RANK[product.unit_type] ?? 40;
  const w = v.weight != null && v.weight > 0 && Number.isFinite(v.weight) ? v.weight : -1;
  return ur * 10_000_000 + w;
}

export type PosCatalogRow = { product: Product; variant: ProductVariant };

export function groupPosCatalogRows(rows: PosCatalogRow[]): Array<{
  title: string;
  sortKey: number;
  rows: PosCatalogRow[];
}> {
  const map = new Map<string, { title: string; sortKey: number; rows: PosCatalogRow[] }>();
  for (const row of rows) {
    const k = posCatalogWeightGroupKey(row.product, row.variant);
    if (!map.has(k)) {
      map.set(k, {
        title: posCatalogSectionTitle(row.product, row.variant),
        sortKey: posCatalogGroupSortKey(row.product, row.variant),
        rows: []
      });
    }
    map.get(k)!.rows.push(row);
  }
  for (const g of map.values()) {
    g.rows.sort((a, b) => a.product.name.localeCompare(b.product.name));
  }
  return Array.from(map.values()).sort((a, b) => {
    if (a.sortKey !== b.sortKey) {
      return a.sortKey - b.sortKey;
    }
    return a.title.localeCompare(b.title);
  });
}
