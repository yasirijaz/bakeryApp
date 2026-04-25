import { invoke } from "@tauri-apps/api/core";
import type {
  AppData,
  Expense,
  InventoryItemType,
  PaymentMethod,
  Product,
  ProductionBatch,
  RawMaterial,
  Sale,
  User,
  WasteEntry
} from "./types";

export interface ActorInput {
  user_id: string;
  role: string;
}

export interface LoginInput {
  username: string;
  password: string;
}

export interface SaleInput {
  actor: ActorInput;
  items: Array<{
    product_id: string;
    quantity: number;
    discount: number;
  }>;
  discount: number;
  payment_method: PaymentMethod;
  customer_name?: string;
  customer_phone?: string;
  cashier?: string;
}

export interface ProductionInput {
  actor: ActorInput;
  product_id: string;
  quantity: number;
  notes?: string;
}

export interface StockInInput {
  actor: ActorInput;
  item_type: InventoryItemType;
  item_id: string;
  quantity: number;
  cost_per_unit?: number;
  reason?: string;
}

export interface WasteInput {
  actor: ActorInput;
  item_type: InventoryItemType;
  item_id: string;
  quantity: number;
  reason: string;
}

export interface ExpenseInput {
  actor: ActorInput;
  category: string;
  amount: number;
  note?: string;
}

export interface ProductInput {
  actor: ActorInput;
  name: string;
  category: string;
  unit_type: string;
  price: number;
  cost: number;
  stock: number;
  low_stock: number;
  barcode?: string;
}

export interface ProductUpdateInput extends ProductInput {
  id: string;
}

export interface RawMaterialInput {
  actor: ActorInput;
  name: string;
  unit: string;
  cost_per_unit: number;
  stock: number;
  low_stock: number;
}

export interface RawMaterialUpdateInput extends RawMaterialInput {
  id: string;
}

export interface DeleteInput {
  actor: ActorInput;
  id: string;
}

export function getAppData(actor: ActorInput): Promise<AppData> {
  return invoke("get_app_data", { input: { actor } });
}

export function login(input: LoginInput): Promise<User> {
  return invoke("login", { input });
}

export function createProduct(input: ProductInput): Promise<Product> {
  return invoke("create_product", { input });
}

export function updateProduct(input: ProductUpdateInput): Promise<Product> {
  return invoke("update_product", { input });
}

export function deleteProduct(input: DeleteInput): Promise<void> {
  return invoke("delete_product", { input });
}

export function createRawMaterial(input: RawMaterialInput): Promise<RawMaterial> {
  return invoke("create_raw_material", { input });
}

export function updateRawMaterial(input: RawMaterialUpdateInput): Promise<RawMaterial> {
  return invoke("update_raw_material", { input });
}

export function deleteRawMaterial(input: DeleteInput): Promise<void> {
  return invoke("delete_raw_material", { input });
}

export function createSale(input: SaleInput): Promise<Sale> {
  return invoke("create_sale", { input });
}

export function produceBatch(input: ProductionInput): Promise<ProductionBatch> {
  return invoke("produce_batch", { input });
}

export function recordStockIn(input: StockInInput): Promise<void> {
  return invoke("record_stock_in", { input });
}

export function recordWaste(input: WasteInput): Promise<WasteEntry> {
  return invoke("record_waste", { input });
}

export function recordExpense(input: ExpenseInput): Promise<Expense> {
  return invoke("record_expense", { input });
}

export interface BackupPathsInfo {
  database_path: string;
  backups_folder: string;
}

export interface BackupCreatedInfo {
  path: string;
  filename: string;
  bytes: number;
}

export interface BackupListItem {
  path: string;
  filename: string;
  bytes: number;
  modified: string;
}

export function getBackupPaths(input: { actor: ActorInput }): Promise<BackupPathsInfo> {
  return invoke("get_backup_paths", { input });
}

export function createBackupFile(input: { actor: ActorInput }): Promise<BackupCreatedInfo> {
  return invoke("create_backup_file", { input });
}

export function listBackupFiles(input: { actor: ActorInput }): Promise<BackupListItem[]> {
  return invoke("list_backup_files", { input });
}

export function exportBackupToPath(input: { actor: ActorInput; dest_path: string }): Promise<BackupCreatedInfo> {
  return invoke("export_backup_to_path", { input });
}

export function restoreFromBackupPath(input: { actor: ActorInput; source_path: string }): Promise<void> {
  return invoke("restore_from_backup_path", { input });
}

export function voidInvoice(input: { actor: ActorInput; sale_id: string; reason?: string }): Promise<Sale> {
  return invoke("void_sale", { input });
}

export interface GoogleDriveStatus {
  connected: boolean;
  auto_backup: boolean;
  last_backup: string | null;
  has_client_in_env: boolean;
  has_client_in_db: boolean;
}

export function getGoogleDriveStatus(input: { actor: ActorInput }): Promise<GoogleDriveStatus> {
  return invoke("get_google_drive_status", { input });
}

export function setGoogleOauthClient(input: {
  actor: ActorInput;
  client_id: string;
  client_secret: string;
}): Promise<void> {
  return invoke("set_google_oauth_client", { input });
}

export function setGoogleDriveAuto(input: { actor: ActorInput; enabled: boolean }): Promise<void> {
  return invoke("set_google_drive_auto", { input });
}

export function googleDriveConnect(input: { actor: ActorInput }): Promise<string> {
  return invoke("google_drive_connect", { input });
}

export function googleDriveDisconnect(input: { actor: ActorInput }): Promise<void> {
  return invoke("google_drive_disconnect", { input });
}

export function googleDriveBackupNow(input: { actor: ActorInput }): Promise<string> {
  return invoke("google_drive_backup_now", { input });
}
