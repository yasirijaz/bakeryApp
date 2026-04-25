export type UnitType = "unit" | "g" | "kg" | "lb" | string;
export type PaymentMethod = "Cash" | "Card" | "JazzCash" | "EasyPaisa";
/** Stock movements / waste may reference a finished good by variant id. */
export type InventoryItemType = "product" | "product_variant" | "raw_material";
export type UserRole = "admin" | "manager" | "salesman";

export interface User {
  id: string;
  username: string;
  display_name: string;
  role: UserRole;
  active: boolean;
}

export interface ProductVariant {
  id: string;
  product_id: string;
  /** Amount for this option in the product's `unit_type` (for `unit`, grams per piece). */
  weight: number | null;
  price: number;
  cost: number;
  stock: number;
  low_stock: number;
  barcode?: string | null;
  sort_order: number;
  active: boolean;
}

export interface Product {
  id: string;
  name: string;
  category: string;
  unit_type: UnitType;
  /** Absolute file path; display via convertFileSrc in the Tauri webview. */
  image_path?: string | null;
  active: boolean;
  /** Weight/price options (e.g. 0.5 lb, 1 lb, 2 lb for one cake). */
  variants: ProductVariant[];
}

export interface RawMaterial {
  id: string;
  name: string;
  unit: string;
  cost_per_unit: number;
  stock: number;
  low_stock: number;
  active: boolean;
}

export interface RecipeIngredient {
  material_id: string;
  material_name: string;
  unit: string;
  quantity: number;
  cost_per_unit: number;
}

export interface Recipe {
  id: string;
  product_id: string;
  product_name: string;
  yield_qty: number;
  ingredients: RecipeIngredient[];
}

export interface SaleLine {
  product_id: string;
  product_variant_id?: string | null;
  product_name: string;
  quantity: number;
  unit_price: number;
  discount: number;
  line_total: number;
}

export interface Sale {
  id: string;
  invoice_no: string;
  created_at: string;
  subtotal: number;
  discount: number;
  total: number;
  payment_method: string;
  cashier: string;
  customer_name?: string | null;
  customer_phone?: string | null;
  voided_at?: string | null;
  void_reason?: string | null;
  voided_by?: string | null;
  items: SaleLine[];
}

export interface InventoryMovement {
  id: string;
  item_type: string;
  item_id: string;
  item_name: string;
  direction: "in" | "out";
  quantity: number;
  reason: string;
  created_at: string;
}

export interface WasteEntry {
  id: string;
  item_type: InventoryItemType;
  item_id: string;
  item_name: string;
  quantity: number;
  reason: string;
  cost_loss: number;
  created_at: string;
}

export interface Expense {
  id: string;
  category: string;
  amount: number;
  note: string;
  created_at: string;
}

export interface ProductionBatch {
  id: string;
  product_id: string;
  product_name: string;
  quantity: number;
  total_cost: number;
  notes: string;
  created_at: string;
}

export interface AppData {
  users: User[];
  products: Product[];
  raw_materials: RawMaterial[];
  recipes: Recipe[];
  recent_sales: Sale[];
  movements: InventoryMovement[];
  waste_entries: WasteEntry[];
  expenses: Expense[];
  production_batches: ProductionBatch[];
}

export interface CartItem {
  product: Product;
  variant: ProductVariant;
  quantity: number;
  discount: number;
}
