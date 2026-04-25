/** Product & inventory unit codes stored in the database. */
export const PRODUCT_UNIT_OPTIONS: ReadonlyArray<{ value: string; label: string }> = [
  { value: "unit", label: "Unit (each)" },
  { value: "g", label: "Gram (g)" },
  { value: "kg", label: "Kilogram (kg)" },
  { value: "lb", label: "Pound (lb)" }
];

export function defaultCartQuantity(unitType: string): number {
  switch (unitType) {
    case "kg":
      return 0.5;
    case "g":
      return 100;
    case "lb":
      return 0.5;
    default:
      return 1;
  }
}

export function cartQuantityStep(unitType: string): string {
  switch (unitType) {
    case "kg":
    case "lb":
      return "0.25";
    case "g":
      return "10";
    default:
      return "1";
  }
}

/** Step for +/- in the cart (not the HTML input step attribute). */
export function cartQuantityDelta(unitType: string): number {
  switch (unitType) {
    case "kg":
    case "lb":
      return 0.25;
    case "g":
      return 10;
    default:
      return 1;
  }
}

/** Minimum sellable / cart quantity for a unit. */
export function minCartQuantity(unitType: string): number {
  if (unitType === "g" || unitType === "unit") {
    return 1;
  }
  return 0.001;
}

export const RAW_MATERIAL_UNIT_OPTIONS: ReadonlyArray<{ value: string; label: string }> = [
  ...PRODUCT_UNIT_OPTIONS,
  { value: "liter", label: "Liter" }
];
