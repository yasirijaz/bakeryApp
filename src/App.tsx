import {
  AlertTriangle,
  Banknote,
  Boxes,
  CalendarDays,
  ChefHat,
  ClipboardList,
  Cloud,
  CreditCard,
  Database,
  FileText,
  Inbox,
  LayoutDashboard,
  LogOut,
  Minus,
  PackagePlus,
  PackageSearch,
  Pencil,
  Plus,
  Printer,
  ReceiptText,
  RefreshCw,
  Search,
  Settings,
  ShoppingCart,
  Trash2,
  WalletCards,
  X
} from "lucide-react";
import { FormEvent, ReactNode, useEffect, useMemo, useState } from "react";
import {
  createProduct,
  createRawMaterial,
  createSale,
  deleteProduct,
  deleteRawMaterial,
  createBackupFile,
  exportBackupToPath,
  getAppData,
  getBackupPaths,
  getGoogleDriveStatus,
  listBackupFiles,
  googleDriveBackupNow,
  googleDriveConnect,
  googleDriveDisconnect,
  login,
  produceBatch,
  recordExpense,
  recordStockIn,
  recordWaste,
  restoreFromBackupPath,
  setGoogleDriveAuto,
  setGoogleOauthClient,
  voidInvoice,
  updateProduct,
  updateRawMaterial
} from "./api";
import type { ActorInput, BackupListItem, GoogleDriveStatus } from "./api";
import { open, save } from "@tauri-apps/plugin-dialog";
import { printProductLabel } from "./printLabel";
import type {
  AppData,
  CartItem,
  Expense,
  InventoryItemType,
  PaymentMethod,
  Product,
  RawMaterial,
  Recipe,
  Sale,
  User,
  UserRole
} from "./types";
import {
  cartQuantityDelta,
  cartQuantityStep,
  defaultCartQuantity,
  minCartQuantity,
  PRODUCT_UNIT_OPTIONS,
  RAW_MATERIAL_UNIT_OPTIONS
} from "./units";

type ViewKey = "pos" | "products" | "inventory" | "production" | "reports" | "settings";
type ReportRange = "today" | "week" | "month" | "custom";
type Notice = { kind: "success" | "error"; message: string } | null;
type ProductFormValues = {
  name: string;
  category: string;
  unit_type: string;
  price: number;
  cost: number;
  stock: number;
  low_stock: number;
  barcode?: string;
};
type RawMaterialFormValues = {
  name: string;
  unit: string;
  cost_per_unit: number;
  stock: number;
  low_stock: number;
};

const money = new Intl.NumberFormat("en-PK", {
  style: "currency",
  currency: "PKR",
  maximumFractionDigits: 0
});

const number = new Intl.NumberFormat("en-PK", {
  maximumFractionDigits: 3
});

const navItems: Array<{ key: ViewKey; label: string; icon: typeof ShoppingCart }> = [
  { key: "pos", label: "Sales POS", icon: ShoppingCart },
  { key: "products", label: "Products", icon: PackageSearch },
  { key: "inventory", label: "Inventory", icon: Boxes },
  { key: "production", label: "Production", icon: ChefHat },
  { key: "reports", label: "Reports", icon: LayoutDashboard },
  { key: "settings", label: "Settings", icon: Settings }
];

const emptyData: AppData = {
  users: [],
  products: [],
  raw_materials: [],
  recipes: [],
  recent_sales: [],
  movements: [],
  waste_entries: [],
  expenses: [],
  production_batches: []
};

const roleLabels: Record<UserRole, string> = {
  admin: "Admin",
  manager: "Manager",
  salesman: "Salesman"
};

function canManage(user: User) {
  return user.role === "admin" || user.role === "manager";
}

function canCreateProduct(user: User) {
  return user.role === "admin";
}

function isInvoiceActive(sale: Sale) {
  return !sale.voided_at;
}

function actorFor(user: User) {
  return {
    user_id: user.id,
    role: user.role
  };
}

function App() {
  const [currentUser, setCurrentUser] = useState<User | null>(null);
  const [view, setView] = useState<ViewKey>("pos");
  const [data, setData] = useState<AppData>(emptyData);
  const [loading, setLoading] = useState(true);
  const [notice, setNotice] = useState<Notice>(null);
  const [activeInvoice, setActiveInvoice] = useState<Sale | null>(null);
  const [reportInvoice, setReportInvoice] = useState<Sale | null>(null);

  async function refresh(showNotice = false) {
    if (!currentUser) return;
    setLoading(true);
    try {
      const next = await getAppData(actorFor(currentUser));
      setData(next);
      if (showNotice) {
        setNotice({ kind: "success", message: "Data refreshed" });
      }
    } catch (error) {
      setNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (currentUser) {
      refresh();
    }
  }, [currentUser]);

  const availableNavItems = useMemo(() => {
    if (!currentUser) return [];
    return navItems.filter((item) => {
      if (item.key === "pos") return true;
      if (item.key === "products") return currentUser.role === "admin";
      if (item.key === "settings") return currentUser.role === "admin";
      return canManage(currentUser);
    });
  }, [currentUser]);

  useEffect(() => {
    if (currentUser && !availableNavItems.some((item) => item.key === view)) {
      setView("pos");
    }
  }, [availableNavItems, currentUser, view]);

  const lowStockCount = useMemo(() => {
    const products = data.products.filter((item) => item.stock <= item.low_stock).length;
    const materials = data.raw_materials.filter((item) => item.stock <= item.low_stock).length;
    return products + materials;
  }, [data.products, data.raw_materials]);

  const todaysSales = useMemo(
    () =>
      data.recent_sales
        .filter((sale) => isToday(sale.created_at) && isInvoiceActive(sale))
        .reduce((sum, sale) => sum + sale.total, 0),
    [data.recent_sales]
  );

  const wasteLoss = useMemo(
    () => data.waste_entries.filter((entry) => isToday(entry.created_at)).reduce((sum, entry) => sum + entry.cost_loss, 0),
    [data.waste_entries]
  );

  const expensesToday = useMemo(
    () => data.expenses.filter((expense) => isToday(expense.created_at)).reduce((sum, expense) => sum + expense.amount, 0),
    [data.expenses]
  );

  if (!currentUser) {
    return (
      <LoginView
        onLogin={async (username, password) => {
          const user = await login({ username, password });
          setCurrentUser(user);
          setNotice(null);
        }}
      />
    );
  }

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand-block">
          <div className="brand-mark">BP</div>
          <div>
            <h1>Bakery POS</h1>
            <p>Offline desktop system</p>
          </div>
        </div>

        <div className="user-card">
          <span>{roleLabels[currentUser.role]}</span>
          <strong>{currentUser.display_name}</strong>
          <button
            onClick={() => {
              setCurrentUser(null);
              setData(emptyData);
              setView("pos");
            }}
          >
            <LogOut size={15} />
            Sign out
          </button>
        </div>

        <nav className="main-nav">
          {availableNavItems.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.key}
                className={view === item.key ? "active" : ""}
                onClick={() => setView(item.key)}
                title={item.label}
              >
                <Icon size={18} />
                <span>{item.label}</span>
              </button>
            );
          })}
        </nav>

        <div className="shift-card">
          <span>Open shift</span>
          <strong>{money.format(todaysSales)}</strong>
          <small>Today sales</small>
        </div>
      </aside>

      <main className="main-panel">
        <header className="topbar">
          <div>
            <p className="eyebrow">Bakery operations</p>
            <h2>{navItems.find((item) => item.key === view)?.label}</h2>
          </div>
          <div className="topbar-actions">
            <Kpi icon={Banknote} label="Sales today" value={money.format(todaysSales)} />
            <Kpi icon={AlertTriangle} label="Low stock" value={String(lowStockCount)} tone={lowStockCount > 0 ? "warn" : "ok"} />
            <Kpi icon={Trash2} label="Waste loss" value={money.format(wasteLoss)} tone={wasteLoss > 0 ? "warn" : "ok"} />
            <button className="icon-button" onClick={() => refresh(true)} title="Refresh data">
              <RefreshCw size={18} />
            </button>
          </div>
        </header>

        {notice && (
          <div className={`notice ${notice.kind}`}>
            <span>{notice.message}</span>
            <button onClick={() => setNotice(null)}>Dismiss</button>
          </div>
        )}

        {loading ? (
          <div className="loading-panel">Loading local database...</div>
        ) : (
          <>
            {view === "pos" && (
              <PosView
                products={data.products}
                onCheckout={async (input) => {
                  const invoice = await createSale({
                    ...input,
                    actor: actorFor(currentUser),
                    cashier: currentUser.display_name
                  });
                  setActiveInvoice(invoice);
                  await refresh();
                  setNotice({ kind: "success", message: `Invoice ${invoice.invoice_no} completed` });
                }}
              />
            )}
            {view === "inventory" && (
              <InventoryView
                products={data.products}
                rawMaterials={data.raw_materials}
                wasteEntries={data.waste_entries}
                onCreateRawMaterial={async (input) => {
                  await createRawMaterial({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Raw material added" });
                }}
                onUpdateRawMaterial={async (input) => {
                  await updateRawMaterial({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Raw material updated" });
                }}
                onDeleteRawMaterial={async (id) => {
                  await deleteRawMaterial({ id, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Raw material deleted" });
                }}
                onStockIn={async (input) => {
                  await recordStockIn({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Stock updated" });
                }}
                onWaste={async (input) => {
                  await recordWaste({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Waste recorded" });
                }}
              />
            )}
            {view === "products" && (
              <ProductManagementView
                products={data.products}
                onCreateProduct={async (input) => {
                  await createProduct({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Product added" });
                }}
                onUpdateProduct={async (input) => {
                  await updateProduct({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Product updated" });
                }}
                onDeleteProduct={async (id) => {
                  await deleteProduct({ id, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Product deleted" });
                }}
              />
            )}
            {view === "production" && (
              <ProductionView
                recipes={data.recipes}
                products={data.products}
                batches={data.production_batches}
                onProduce={async (input) => {
                  await produceBatch({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Production batch posted" });
                }}
              />
            )}
            {view === "reports" && (
              <ReportsView
                data={data}
                currentUser={currentUser}
                expensesToday={expensesToday}
                onSelectInvoice={setReportInvoice}
                onExpense={async (input) => {
                  const expense = await recordExpense({ ...input, actor: actorFor(currentUser) });
                  await refresh();
                  setNotice({ kind: "success", message: "Expense recorded" });
                  return expense;
                }}
              />
            )}
            {view === "settings" && (
              <SettingsView actor={actorFor(currentUser)} onNotice={setNotice} />
            )}
          </>
        )}
      </main>

      {(activeInvoice || reportInvoice) && (
        <InvoiceModal
          invoice={activeInvoice ?? reportInvoice!}
          onClose={() => {
            setActiveInvoice(null);
            setReportInvoice(null);
          }}
          currentUser={currentUser}
          onVoided={async () => {
            setNotice({ kind: "success", message: "Invoice voided. Stock was returned." });
            setActiveInvoice(null);
            setReportInvoice(null);
            await refresh();
          }}
        />
      )}
    </div>
  );
}

function LoginView({ onLogin }: { onLogin: (username: string, password: string) => Promise<void> }) {
  const [username, setUsername] = useState("admin");
  const [password, setPassword] = useState("admin123");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    setBusy(true);
    try {
      await onLogin(username, password);
    } catch (err) {
      setError(getErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="login-screen">
      <form className="login-panel" onSubmit={submit}>
        <div className="brand-block login-brand">
          <div className="brand-mark">BP</div>
          <div>
            <h1>Bakery POS</h1>
            <p>Role based access</p>
          </div>
        </div>
        <label>
          Username
          <input value={username} onChange={(event) => setUsername(event.target.value)} autoFocus />
        </label>
        <label>
          Password
          <input type="password" value={password} onChange={(event) => setPassword(event.target.value)} />
        </label>
        {error && <div className="form-error">{error}</div>}
        <button className="primary-action" disabled={busy}>
          {busy ? "Signing in..." : "Sign In"}
        </button>
        <div className="demo-users">
          <span>admin / admin123</span>
          <span>manager / manager123</span>
          <span>salesman / sales123</span>
        </div>
      </form>
    </main>
  );
}

function Kpi({
  icon: Icon,
  label,
  value,
  tone = "neutral"
}: {
  icon: typeof Banknote;
  label: string;
  value: string;
  tone?: "neutral" | "warn" | "ok";
}) {
  return (
    <div className={`kpi ${tone}`}>
      <Icon size={17} />
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

function PosView({
  products,
  onCheckout
}: {
  products: Product[];
  onCheckout: (input: {
    items: Array<{ product_id: string; quantity: number; discount: number }>;
    discount: number;
    payment_method: PaymentMethod;
    customer_name?: string;
    customer_phone?: string;
    cashier?: string;
  }) => Promise<void>;
}) {
  const [query, setQuery] = useState("");
  const [cart, setCart] = useState<CartItem[]>([]);
  const [overallDiscount, setOverallDiscount] = useState(0);
  const [paymentMethod, setPaymentMethod] = useState<PaymentMethod>("Cash");
  const [customerName, setCustomerName] = useState("");
  const [customerPhone, setCustomerPhone] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const categories = useMemo(() => Array.from(new Set(products.map((item) => item.category))), [products]);
  const filteredProducts = useMemo(() => {
    const value = query.trim().toLowerCase();
    if (!value) return products;
    return products.filter((item) =>
      [item.name, item.category, item.barcode ?? ""].some((field) => field.toLowerCase().includes(value))
    );
  }, [products, query]);

  const subtotal = cart.reduce((sum, item) => sum + item.product.price * item.quantity - item.discount, 0);
  const total = Math.max(0, subtotal - overallDiscount);
  const grossProfit = cart.reduce(
    (sum, item) => sum + (item.product.price - item.product.cost) * item.quantity - item.discount,
    0
  );

  function addToCart(product: Product) {
    setCart((current) => {
      const u = product.unit_type;
      const existing = current.find((item) => item.product.id === product.id);
      if (existing) {
        return current.map((item) =>
          item.product.id === product.id
            ? {
                ...item,
                quantity: roundQty(item.quantity + cartQuantityDelta(u), u)
              }
            : item
        );
      }
      return [...current, { product, quantity: defaultCartQuantity(u), discount: 0 }];
    });
  }

  function updateCart(productId: string, patch: Partial<Pick<CartItem, "quantity" | "discount">>) {
    setCart((current) =>
      current.map((item) => {
        if (item.product.id !== productId) return item;
        const u = item.product.unit_type;
        const nextQty =
          patch.quantity !== undefined
            ? Math.max(minCartQuantity(u), roundQty(patch.quantity, u))
            : item.quantity;
        return {
          ...item,
          quantity: nextQty,
          discount: Math.max(0, patch.discount ?? item.discount)
        };
      })
    );
  }

  async function checkout() {
    setError(null);
    if (cart.length === 0) {
      setError("Add at least one item before checkout.");
      return;
    }

    setBusy(true);
    try {
      await onCheckout({
        items: cart.map((item) => ({
          product_id: item.product.id,
          quantity: item.quantity,
          discount: item.discount
        })),
        discount: overallDiscount,
        payment_method: paymentMethod,
        customer_name: customerName.trim() || undefined,
        customer_phone: customerPhone.trim() || undefined,
        cashier: "Cashier"
      });
      setCart([]);
      setOverallDiscount(0);
      setCustomerName("");
      setCustomerPhone("");
    } catch (err) {
      setError(getErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="pos-grid">
      <div className="catalog-panel">
        <div className="panel-toolbar">
          <div className="search-field">
            <Search size={18} />
            <input
              autoFocus
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Scan barcode or search item"
            />
          </div>
          <div className="category-strip">
            {categories.map((category) => (
              <button key={category} onClick={() => setQuery(category)}>
                {category}
              </button>
            ))}
          </div>
        </div>

        <div className="product-grid">
          {filteredProducts.map((product) => (
            <button key={product.id} className="product-tile" onClick={() => addToCart(product)}>
              <span>{product.category}</span>
              <strong>{product.name}</strong>
              <small>
                {money.format(product.price)} / {product.unit_type}
              </small>
              <em className={product.stock <= product.low_stock ? "low" : ""}>
                {number.format(product.stock)} {product.unit_type} in stock
              </em>
            </button>
          ))}
        </div>
      </div>

      <aside className="cart-panel">
        <div className="cart-header">
          <div>
            <p className="eyebrow">Current sale</p>
            <h3>Cart</h3>
          </div>
          <button className="icon-button" onClick={() => setCart([])} title="Clear cart">
            <Trash2 size={17} />
          </button>
        </div>

        <div className="cart-lines">
          {cart.length === 0 ? (
            <div className="empty-state">No items added.</div>
          ) : (
            cart.map((item) => (
              <div className="cart-line" key={item.product.id}>
                <div className="cart-line-main">
                  <strong>{item.product.name}</strong>
                  <small>
                    {money.format(item.product.price)} / {item.product.unit_type}
                  </small>
                </div>
                <div className="qty-controls">
                  <button
                    className="icon-button small"
                    onClick={() =>
                      updateCart(item.product.id, {
                        quantity: item.quantity - cartQuantityDelta(item.product.unit_type)
                      })
                    }
                    title="Decrease quantity"
                  >
                    <Minus size={14} />
                  </button>
                  <input
                    type="number"
                    min={minCartQuantity(item.product.unit_type)}
                    step={cartQuantityStep(item.product.unit_type)}
                    value={item.quantity}
                    onChange={(event) => updateCart(item.product.id, { quantity: Number(event.target.value) || 0 })}
                  />
                  <button
                    className="icon-button small"
                    onClick={() =>
                      updateCart(item.product.id, {
                        quantity: item.quantity + cartQuantityDelta(item.product.unit_type)
                      })
                    }
                    title="Increase quantity"
                  >
                    <Plus size={14} />
                  </button>
                </div>
                <label className="compact-input">
                  Discount
                  <input
                    type="number"
                    min="0"
                    value={item.discount}
                    onChange={(event) => updateCart(item.product.id, { discount: Number(event.target.value) || 0 })}
                  />
                </label>
                <strong className="line-total">{money.format(item.product.price * item.quantity - item.discount)}</strong>
              </div>
            ))
          )}
        </div>

        <div className="customer-row">
          <input value={customerName} onChange={(event) => setCustomerName(event.target.value)} placeholder="Customer name" />
          <input value={customerPhone} onChange={(event) => setCustomerPhone(event.target.value)} placeholder="Phone" />
        </div>

        <div className="payment-row">
          {(["Cash", "Card", "JazzCash", "EasyPaisa"] as PaymentMethod[]).map((method) => (
            <button
              key={method}
              className={paymentMethod === method ? "selected" : ""}
              onClick={() => setPaymentMethod(method)}
            >
              {method === "Cash" && <Banknote size={16} />}
              {method === "Card" && <CreditCard size={16} />}
              {(method === "JazzCash" || method === "EasyPaisa") && <WalletCards size={16} />}
              {method}
            </button>
          ))}
        </div>

        <div className="totals-panel">
          <label>
            Overall discount
            <input
              type="number"
              min="0"
              value={overallDiscount}
              onChange={(event) => setOverallDiscount(Number(event.target.value) || 0)}
            />
          </label>
          <div>
            <span>Subtotal</span>
            <strong>{money.format(subtotal)}</strong>
          </div>
          <div>
            <span>Estimated margin</span>
            <strong>{money.format(Math.max(0, grossProfit - overallDiscount))}</strong>
          </div>
          <div className="grand-total">
            <span>Total</span>
            <strong>{money.format(total)}</strong>
          </div>
        </div>

        {error && <div className="form-error">{error}</div>}

        <button className="primary-action" onClick={checkout} disabled={busy || cart.length === 0}>
          <ReceiptText size={19} />
          {busy ? "Posting sale..." : "Checkout and Invoice"}
        </button>
      </aside>
    </section>
  );
}

function InventoryView({
  products,
  rawMaterials,
  wasteEntries,
  onCreateRawMaterial,
  onUpdateRawMaterial,
  onDeleteRawMaterial,
  onStockIn,
  onWaste
}: {
  products: Product[];
  rawMaterials: RawMaterial[];
  wasteEntries: AppData["waste_entries"];
  onCreateRawMaterial: (input: RawMaterialFormValues) => Promise<void>;
  onUpdateRawMaterial: (input: RawMaterialFormValues & { id: string }) => Promise<void>;
  onDeleteRawMaterial: (id: string) => Promise<void>;
  onStockIn: (input: {
    item_type: InventoryItemType;
    item_id: string;
    quantity: number;
    cost_per_unit?: number;
    reason?: string;
  }) => Promise<void>;
  onWaste: (input: {
    item_type: InventoryItemType;
    item_id: string;
    quantity: number;
    reason: string;
  }) => Promise<void>;
}) {
  const [editingMaterial, setEditingMaterial] = useState<RawMaterial | null>(null);
  const [rawMaterialModalOpen, setRawMaterialModalOpen] = useState(false);
  const [stockInModalOpen, setStockInModalOpen] = useState(false);
  const [wasteModalOpen, setWasteModalOpen] = useState(false);

  return (
    <section className="inventory-layout">
      <div className="stack">
        <div className="table-panel">
          <div className="section-heading">
            <div>
              <p className="eyebrow">Ingredients</p>
              <h3>Raw materials</h3>
            </div>
            <div className="inventory-toolbar-actions">
              <button
                type="button"
                className="secondary-action"
                onClick={() => setRawMaterialModalOpen(true)}
              >
                <PackagePlus size={16} strokeWidth={2} />
                New raw material
              </button>
              <button type="button" className="secondary-action" onClick={() => setStockInModalOpen(true)}>
                <Inbox size={16} strokeWidth={2} />
                Stock in
              </button>
              <button
                type="button"
                className="secondary-action danger-ghost"
                onClick={() => setWasteModalOpen(true)}
              >
                <Trash2 size={16} strokeWidth={2} />
                Record waste
              </button>
            </div>
          </div>
          <RawMaterialActionTable
            rawMaterials={rawMaterials}
            onEdit={setEditingMaterial}
            onDelete={async (material) => {
              if (window.confirm(`Delete ${material.name}? It will be hidden from inventory lists.`)) {
                await onDeleteRawMaterial(material.id);
              }
            }}
          />
        </div>

        <div className="table-panel">
          <div className="section-heading">
            <div>
              <p className="eyebrow">Loss tracking</p>
              <h3>Waste records</h3>
            </div>
            <Trash2 size={20} />
          </div>
          <WasteRecordsTable entries={wasteEntries} />
        </div>
      </div>

      {rawMaterialModalOpen && (
        <EditModal title="New raw material" onClose={() => setRawMaterialModalOpen(false)}>
          <RawMaterialForm
            hideFormHeader
            onCancel={() => setRawMaterialModalOpen(false)}
            onSubmit={async (input) => {
              await onCreateRawMaterial(input);
              setRawMaterialModalOpen(false);
            }}
          />
        </EditModal>
      )}

      {stockInModalOpen && (
        <EditModal title="Stock in" onClose={() => setStockInModalOpen(false)}>
          <StockInForm
            hideFormHeader
            products={products}
            rawMaterials={rawMaterials}
            onSubmit={async (input) => {
              await onStockIn(input);
              setStockInModalOpen(false);
            }}
          />
        </EditModal>
      )}

      {wasteModalOpen && (
        <EditModal title="Record waste" onClose={() => setWasteModalOpen(false)}>
          <WasteForm
            hideFormHeader
            products={products}
            rawMaterials={rawMaterials}
            onSubmit={async (input) => {
              await onWaste(input);
              setWasteModalOpen(false);
            }}
          />
        </EditModal>
      )}

      {editingMaterial && (
        <EditModal title="Edit raw material" onClose={() => setEditingMaterial(null)}>
          <RawMaterialForm
            initialMaterial={editingMaterial}
            submitLabel="Save raw material"
            hideFormHeader
            onCancel={() => setEditingMaterial(null)}
            onSubmit={async (input) => {
              await onUpdateRawMaterial({ ...input, id: editingMaterial.id });
              setEditingMaterial(null);
            }}
          />
        </EditModal>
      )}
    </section>
  );
}

function ProductForm({
  initialProduct,
  submitLabel = "Add Product",
  onCancel,
  onSubmit
}: {
  initialProduct?: Product;
  submitLabel?: string;
  onCancel?: () => void;
  onSubmit: (input: ProductFormValues) => Promise<void>;
}) {
  const [name, setName] = useState(initialProduct?.name ?? "");
  const [category, setCategory] = useState(initialProduct?.category ?? "Cakes");
  const [unitType, setUnitType] = useState(initialProduct?.unit_type ?? "unit");
  const [price, setPrice] = useState(initialProduct?.price ?? 0);
  const [cost, setCost] = useState(initialProduct?.cost ?? 0);
  const [stock, setStock] = useState(initialProduct?.stock ?? 0);
  const [lowStock, setLowStock] = useState(initialProduct?.low_stock ?? 0);
  const [barcode, setBarcode] = useState(initialProduct?.barcode ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setName(initialProduct?.name ?? "");
    setCategory(initialProduct?.category ?? "Cakes");
    setUnitType(initialProduct?.unit_type ?? "unit");
    setPrice(initialProduct?.price ?? 0);
    setCost(initialProduct?.cost ?? 0);
    setStock(initialProduct?.stock ?? 0);
    setLowStock(initialProduct?.low_stock ?? 0);
    setBarcode(initialProduct?.barcode ?? "");
  }, [initialProduct]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    setBusy(true);
    try {
      await onSubmit({
        name,
        category,
        unit_type: unitType,
        price,
        cost,
        stock,
        low_stock: lowStock,
        barcode: barcode.trim() || undefined
      });
      if (!initialProduct) {
        setName("");
        setPrice(0);
        setCost(0);
        setStock(0);
        setLowStock(0);
        setBarcode("");
      }
    } catch (err) {
      setError(getErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="form-panel" onSubmit={submit}>
      <div className="section-heading">
        <div>
          <p className="eyebrow">Admin</p>
          <h3>{initialProduct ? "Edit Product" : "New Product"}</h3>
        </div>
        <PackagePlus size={20} />
      </div>
      <label>
        Product name
        <input value={name} onChange={(event) => setName(event.target.value)} placeholder="e.g. Strawberry Cupcake" />
      </label>
      <div className="form-grid-two">
        <label>
          Category
          <input value={category} onChange={(event) => setCategory(event.target.value)} />
        </label>
        <label>
          Unit
          <select value={unitType} onChange={(event) => setUnitType(event.target.value)}>
            {PRODUCT_UNIT_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="form-grid-two">
        <label>
          Sale price
          <input type="number" min="0" value={price} onChange={(event) => setPrice(Number(event.target.value))} />
        </label>
        <label>
          Cost
          <input type="number" min="0" value={cost} onChange={(event) => setCost(Number(event.target.value))} />
        </label>
      </div>
      <div className="form-grid-two">
        <label>
          Opening stock
          <input type="number" min="0" value={stock} onChange={(event) => setStock(Number(event.target.value))} />
        </label>
        <label>
          Low stock alert
          <input type="number" min="0" value={lowStock} onChange={(event) => setLowStock(Number(event.target.value))} />
        </label>
      </div>
      <label>
        Barcode
        <input value={barcode} onChange={(event) => setBarcode(event.target.value)} placeholder="Optional" />
      </label>
      {error && <div className="form-error">{error}</div>}
      <div className="form-actions">
        {initialProduct && (
          <button
            type="button"
            className="secondary-action"
            onClick={() =>
              printProductLabel({
                ...initialProduct,
                name: name.trim() || initialProduct.name,
                category: category.trim() || initialProduct.category,
                unit_type: unitType,
                price,
                cost,
                stock,
                low_stock: lowStock,
                barcode: barcode.trim() || undefined
              })
            }
          >
            <Printer size={16} strokeWidth={2} />
            Print label
          </button>
        )}
        {onCancel && (
          <button type="button" className="secondary-action" onClick={onCancel}>
            Cancel
          </button>
        )}
        <button className="secondary-action" disabled={busy || !name.trim() || price <= 0}>
          {busy ? "Saving..." : submitLabel}
        </button>
      </div>
    </form>
  );
}

function ProductManagementView({
  products,
  onCreateProduct,
  onUpdateProduct,
  onDeleteProduct
}: {
  products: Product[];
  onCreateProduct: (input: ProductFormValues) => Promise<void>;
  onUpdateProduct: (input: ProductFormValues & { id: string }) => Promise<void>;
  onDeleteProduct: (id: string) => Promise<void>;
}) {
  const [editingProduct, setEditingProduct] = useState<Product | null>(null);
  const totalProducts = products.length;
  const lowStockProducts = products.filter((product) => product.stock <= product.low_stock).length;
  const inventoryValue = products.reduce((sum, product) => sum + product.cost * product.stock, 0);

  return (
    <section className="products-layout">
      <div className="product-admin-hero">
        <div>
          <p className="eyebrow">Admin product setup</p>
          <h3>Add new bakery items here</h3>
          <span>Use this page when you introduce new cakes, breads, biscuits, pastries, or packed items.</span>
        </div>
        <div className="product-admin-stats">
          <MetricBlock label="Products" value={String(totalProducts)} />
          <MetricBlock label="Low stock" value={String(lowStockProducts)} />
          <MetricBlock label="Product value" value={money.format(inventoryValue)} />
        </div>
      </div>

      <div className="two-column product-admin-grid">
        <ProductForm onSubmit={onCreateProduct} />

        <div className="table-panel">
          <div className="section-heading">
            <div>
              <p className="eyebrow">Current catalog</p>
              <h3>Products List</h3>
            </div>
            <PackageSearch size={20} />
          </div>
          <ProductActionTable
            products={products}
            canEdit
            onEdit={setEditingProduct}
            onDelete={async (product) => {
              if (window.confirm(`Delete ${product.name}? It will be hidden from POS and inventory lists.`)) {
                await onDeleteProduct(product.id);
              }
            }}
          />
        </div>
      </div>

      {editingProduct && (
        <EditModal title="Edit Product" onClose={() => setEditingProduct(null)}>
          <ProductForm
            initialProduct={editingProduct}
            submitLabel="Save Product"
            onCancel={() => setEditingProduct(null)}
            onSubmit={async (input) => {
              await onUpdateProduct({ ...input, id: editingProduct.id });
              setEditingProduct(null);
            }}
          />
        </EditModal>
      )}
    </section>
  );
}

function ProductActionTable({
  products,
  canEdit,
  onEdit,
  onDelete
}: {
  products: Product[];
  canEdit: boolean;
  onEdit: (product: Product) => void;
  onDelete: (product: Product) => Promise<void>;
}) {
  return (
    <div className="data-table">
      <table>
        <thead>
          <tr>
            <th>Product</th>
            <th>Category</th>
            <th>Unit</th>
            <th>Price</th>
            <th>Stock</th>
            <th>Low level</th>
            <th>Cost</th>
            <th>Barcode</th>
            <th className="col-label-print">Label</th>
            {canEdit && <th>Actions</th>}
          </tr>
        </thead>
        <tbody>
          {products.map((product) => (
            <tr key={product.id} className={product.stock <= product.low_stock ? "risk-row" : ""}>
              <td>{product.name}</td>
              <td>{product.category}</td>
              <td>{product.unit_type}</td>
              <td>{money.format(product.price)}</td>
              <td>
                {number.format(product.stock)} {product.unit_type}
              </td>
              <td>
                {number.format(product.low_stock)} {product.unit_type}
              </td>
              <td>{money.format(product.cost)}</td>
              <td>{product.barcode || "-"}</td>
              <td className="col-label-print">
                <button
                  type="button"
                  className="icon-button small"
                  onClick={() => printProductLabel(product)}
                  title="Print 2×1 price label"
                >
                  <Printer size={14} />
                </button>
              </td>
              {canEdit && (
                <td>
                  <ActionButtons onEdit={() => onEdit(product)} onDelete={() => onDelete(product)} />
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function RawMaterialActionTable({
  rawMaterials,
  onEdit,
  onDelete
}: {
  rawMaterials: RawMaterial[];
  onEdit: (material: RawMaterial) => void;
  onDelete: (material: RawMaterial) => Promise<void>;
}) {
  return (
    <div className="data-table">
      <table>
        <thead>
          <tr>
            <th>Raw material</th>
            <th>Unit</th>
            <th>Stock</th>
            <th>Low level</th>
            <th>Cost/unit</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {rawMaterials.map((material) => (
            <tr key={material.id} className={material.stock <= material.low_stock ? "risk-row" : ""}>
              <td>{material.name}</td>
              <td>{material.unit}</td>
              <td>
                {number.format(material.stock)} {material.unit}
              </td>
              <td>
                {number.format(material.low_stock)} {material.unit}
              </td>
              <td>{money.format(material.cost_per_unit)}</td>
              <td>
                <ActionButtons onEdit={() => onEdit(material)} onDelete={() => onDelete(material)} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function RawMaterialForm({
  initialMaterial,
  submitLabel = "Add Raw Material",
  hideFormHeader,
  onCancel,
  onSubmit
}: {
  initialMaterial?: RawMaterial;
  submitLabel?: string;
  /** When true, omit the large in-form title (e.g. modal already has a title). */
  hideFormHeader?: boolean;
  onCancel?: () => void;
  onSubmit: (input: RawMaterialFormValues) => Promise<void>;
}) {
  const [name, setName] = useState(initialMaterial?.name ?? "");
  const [unit, setUnit] = useState(initialMaterial?.unit ?? "kg");
  const [costPerUnit, setCostPerUnit] = useState(initialMaterial?.cost_per_unit ?? 0);
  const [stock, setStock] = useState(initialMaterial?.stock ?? 0);
  const [lowStock, setLowStock] = useState(initialMaterial?.low_stock ?? 0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setName(initialMaterial?.name ?? "");
    setUnit(initialMaterial?.unit ?? "kg");
    setCostPerUnit(initialMaterial?.cost_per_unit ?? 0);
    setStock(initialMaterial?.stock ?? 0);
    setLowStock(initialMaterial?.low_stock ?? 0);
  }, [initialMaterial]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    setBusy(true);
    try {
      await onSubmit({
        name,
        unit,
        cost_per_unit: costPerUnit,
        stock,
        low_stock: lowStock
      });
      if (!initialMaterial) {
        setName("");
        setCostPerUnit(0);
        setStock(0);
        setLowStock(0);
      }
    } catch (err) {
      setError(getErrorMessage(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="form-panel" onSubmit={submit}>
      {!hideFormHeader && (
        <div className="section-heading">
          <div>
            <p className="eyebrow">Ingredients</p>
            <h3>{initialMaterial ? "Edit Raw Material" : "New Raw Material"}</h3>
          </div>
          <PackagePlus size={20} />
        </div>
      )}
      <label>
        Name
        <input value={name} onChange={(event) => setName(event.target.value)} placeholder="e.g. Strawberry puree" />
      </label>
      <div className="form-grid-two">
        <label>
          Unit
          <select value={unit} onChange={(event) => setUnit(event.target.value)}>
            {RAW_MATERIAL_UNIT_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
        </label>
        <label>
          Cost per unit
          <input type="number" min="0" value={costPerUnit} onChange={(event) => setCostPerUnit(Number(event.target.value))} />
        </label>
      </div>
      <div className="form-grid-two">
        <label>
          Stock
          <input type="number" min="0" value={stock} onChange={(event) => setStock(Number(event.target.value))} />
        </label>
        <label>
          Low stock alert
          <input type="number" min="0" value={lowStock} onChange={(event) => setLowStock(Number(event.target.value))} />
        </label>
      </div>
      {error && <div className="form-error">{error}</div>}
      <div className="form-actions">
        {onCancel && (
          <button type="button" className="secondary-action" onClick={onCancel}>
            Cancel
          </button>
        )}
        <button className="secondary-action" disabled={busy || !name.trim()}>
          {busy ? "Saving..." : submitLabel}
        </button>
      </div>
    </form>
  );
}

function WasteRecordsTable({ entries }: { entries: AppData["waste_entries"] }) {
  if (entries.length === 0) {
    return <div className="empty-state">No waste records yet.</div>;
  }

  return (
    <div className="data-table">
      <table>
        <thead>
          <tr>
            <th>Date</th>
            <th>Item</th>
            <th>Type</th>
            <th>Quantity</th>
            <th>Reason</th>
            <th>Loss</th>
          </tr>
        </thead>
        <tbody>
          {entries.map((entry) => (
            <tr key={entry.id}>
              <td>{formatDate(entry.created_at)}</td>
              <td>{entry.item_name}</td>
              <td>{entry.item_type === "product" ? "Product" : "Raw material"}</td>
              <td>{number.format(entry.quantity)}</td>
              <td>{entry.reason}</td>
              <td>{money.format(entry.cost_loss)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function ActionButtons({ onEdit, onDelete }: { onEdit: () => void; onDelete: () => void }) {
  return (
    <div className="action-buttons">
      <button type="button" className="icon-button small" onClick={onEdit} title="Edit">
        <Pencil size={14} />
      </button>
      <button type="button" className="icon-button small danger-icon" onClick={onDelete} title="Delete">
        <Trash2 size={14} />
      </button>
    </div>
  );
}

function StockInForm({
  products,
  rawMaterials,
  hideFormHeader,
  onSubmit
}: {
  products: Product[];
  rawMaterials: RawMaterial[];
  hideFormHeader?: boolean;
  onSubmit: (input: {
    item_type: InventoryItemType;
    item_id: string;
    quantity: number;
    cost_per_unit?: number;
    reason?: string;
  }) => Promise<void>;
}) {
  const [itemType, setItemType] = useState<InventoryItemType>("raw_material");
  const [itemId, setItemId] = useState(rawMaterials[0]?.id ?? "");
  const [quantity, setQuantity] = useState(1);
  const [cost, setCost] = useState("");
  const [reason, setReason] = useState("purchase");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setItemId(itemType === "raw_material" ? rawMaterials[0]?.id ?? "" : products[0]?.id ?? "");
  }, [itemType, products, rawMaterials]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      await onSubmit({
        item_type: itemType,
        item_id: itemId,
        quantity,
        cost_per_unit: cost ? Number(cost) : undefined,
        reason
      });
      setQuantity(1);
      setCost("");
    } finally {
      setBusy(false);
    }
  }

  const options = itemType === "raw_material" ? rawMaterials : products;

  return (
    <form className="form-panel" onSubmit={submit}>
      {!hideFormHeader && (
        <div className="section-heading">
          <div>
            <p className="eyebrow">Purchase or adjustment</p>
            <h3>Stock In</h3>
          </div>
          <PackagePlus size={20} />
        </div>
      )}

      <SegmentedControl
        value={itemType}
        options={[
          { value: "raw_material", label: "Raw material" },
          { value: "product", label: "Product" }
        ]}
        onChange={(value) => setItemType(value as InventoryItemType)}
      />

      <label>
        Item
        <select value={itemId} onChange={(event) => setItemId(event.target.value)}>
          {options.map((item) => (
            <option key={item.id} value={item.id}>
              {item.name}
            </option>
          ))}
        </select>
      </label>
      <label>
        Quantity
        <input type="number" min="0.001" step="0.001" value={quantity} onChange={(event) => setQuantity(Number(event.target.value))} />
      </label>
      {itemType === "raw_material" && (
        <label>
          New cost per unit
          <input value={cost} onChange={(event) => setCost(event.target.value)} placeholder="Optional" type="number" min="0" />
        </label>
      )}
      <label>
        Reason
        <select value={reason} onChange={(event) => setReason(event.target.value)}>
          <option value="purchase">Purchase</option>
          <option value="opening stock">Opening stock</option>
          <option value="correction">Correction</option>
        </select>
      </label>
      <button className="secondary-action" disabled={busy || !itemId}>
        {busy ? "Saving..." : "Post Stock In"}
      </button>
    </form>
  );
}

function WasteForm({
  products,
  rawMaterials,
  hideFormHeader,
  onSubmit
}: {
  products: Product[];
  rawMaterials: RawMaterial[];
  hideFormHeader?: boolean;
  onSubmit: (input: {
    item_type: InventoryItemType;
    item_id: string;
    quantity: number;
    reason: string;
  }) => Promise<void>;
}) {
  const [itemType, setItemType] = useState<InventoryItemType>("product");
  const [itemId, setItemId] = useState(products[0]?.id ?? "");
  const [quantity, setQuantity] = useState(1);
  const [reason, setReason] = useState("expired");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setItemId(itemType === "raw_material" ? rawMaterials[0]?.id ?? "" : products[0]?.id ?? "");
  }, [itemType, products, rawMaterials]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      await onSubmit({ item_type: itemType, item_id: itemId, quantity, reason });
      setQuantity(1);
    } finally {
      setBusy(false);
    }
  }

  const options = itemType === "raw_material" ? rawMaterials : products;

  return (
    <form className="form-panel warning-panel" onSubmit={submit}>
      {!hideFormHeader && (
        <div className="section-heading">
          <div>
            <p className="eyebrow">Loss tracking</p>
            <h3>Waste Entry</h3>
          </div>
          <Trash2 size={20} />
        </div>
      )}

      <SegmentedControl
        value={itemType}
        options={[
          { value: "product", label: "Product" },
          { value: "raw_material", label: "Raw material" }
        ]}
        onChange={(value) => setItemType(value as InventoryItemType)}
      />

      <label>
        Item
        <select value={itemId} onChange={(event) => setItemId(event.target.value)}>
          {options.map((item) => (
            <option key={item.id} value={item.id}>
              {item.name}
            </option>
          ))}
        </select>
      </label>
      <label>
        Quantity
        <input type="number" min="0.001" step="0.001" value={quantity} onChange={(event) => setQuantity(Number(event.target.value))} />
      </label>
      <label>
        Reason
        <select value={reason} onChange={(event) => setReason(event.target.value)}>
          <option value="expired">Expired</option>
          <option value="damaged">Damaged</option>
          <option value="production loss">Production loss</option>
          <option value="returned">Returned</option>
        </select>
      </label>
      <button className="secondary-action danger" disabled={busy || !itemId}>
        {busy ? "Saving..." : "Record Waste"}
      </button>
    </form>
  );
}

function ProductionView({
  recipes,
  products,
  batches,
  onProduce
}: {
  recipes: Recipe[];
  products: Product[];
  batches: Array<{ id: string; product_name: string; quantity: number; total_cost: number; notes: string; created_at: string }>;
  onProduce: (input: { product_id: string; quantity: number; notes?: string }) => Promise<void>;
}) {
  const [productId, setProductId] = useState(recipes[0]?.product_id ?? "");
  const [quantity, setQuantity] = useState(1);
  const [notes, setNotes] = useState("");
  const [busy, setBusy] = useState(false);
  const selectedRecipe = recipes.find((recipe) => recipe.product_id === productId);
  const selectedProduct = products.find((product) => product.id === productId);
  const estimatedCost = selectedRecipe
    ? selectedRecipe.ingredients.reduce(
        (sum, ingredient) => sum + ingredient.quantity * (quantity / selectedRecipe.yield_qty) * ingredient.cost_per_unit,
        0
      )
    : 0;

  useEffect(() => {
    if (!productId && recipes[0]) setProductId(recipes[0].product_id);
  }, [productId, recipes]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      await onProduce({ product_id: productId, quantity, notes });
      setQuantity(1);
      setNotes("");
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="two-column production-layout">
      <form className="form-panel production-form" onSubmit={submit}>
        <div className="section-heading">
          <div>
            <p className="eyebrow">Recipe based stock</p>
            <h3>Produce Batch</h3>
          </div>
          <ChefHat size={21} />
        </div>
        <label>
          Product
          <select value={productId} onChange={(event) => setProductId(event.target.value)}>
            {recipes.map((recipe) => (
              <option key={recipe.id} value={recipe.product_id}>
                {recipe.product_name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Quantity to produce
          <input type="number" min="0.001" step="0.001" value={quantity} onChange={(event) => setQuantity(Number(event.target.value))} />
        </label>
        <label>
          Notes
          <textarea value={notes} onChange={(event) => setNotes(event.target.value)} placeholder="Batch notes" />
        </label>

        <div className="recipe-summary">
          <div>
            <span>Current stock</span>
            <strong>
              {selectedProduct ? `${number.format(selectedProduct.stock)} ${selectedProduct.unit_type}` : "-"}
            </strong>
          </div>
          <div>
            <span>Estimated cost</span>
            <strong>{money.format(estimatedCost)}</strong>
          </div>
          <div>
            <span>Cost per output</span>
            <strong>{money.format(quantity > 0 ? estimatedCost / quantity : 0)}</strong>
          </div>
        </div>
        <button className="primary-action" disabled={busy || !productId}>
          {busy ? "Posting batch..." : "Post Production Batch"}
        </button>
      </form>

      <div className="stack">
        <div className="table-panel">
          <div className="section-heading">
            <div>
              <p className="eyebrow">Recipes</p>
              <h3>Ingredient formulas</h3>
            </div>
          </div>
          <div className="recipe-list">
            {recipes.map((recipe) => (
              <article key={recipe.id} className="recipe-card">
                <div>
                  <strong>{recipe.product_name}</strong>
                  <span>Yield: {number.format(recipe.yield_qty)}</span>
                </div>
                <ul>
                  {recipe.ingredients.map((ingredient) => (
                    <li key={ingredient.material_id}>
                      <span>{ingredient.material_name}</span>
                      <strong>
                        {number.format(ingredient.quantity)} {ingredient.unit}
                      </strong>
                    </li>
                  ))}
                </ul>
              </article>
            ))}
          </div>
        </div>
        <div className="table-panel">
          <div className="section-heading">
            <div>
              <p className="eyebrow">Recent</p>
              <h3>Production batches</h3>
            </div>
          </div>
          <SimpleRows
            rows={batches.map((batch) => ({
              id: batch.id,
              title: batch.product_name,
              meta: `${number.format(batch.quantity)} produced`,
              value: money.format(batch.total_cost)
            }))}
          />
        </div>
      </div>
    </section>
  );
}

function ReportsView({
  data,
  currentUser,
  expensesToday,
  onSelectInvoice,
  onExpense
}: {
  data: AppData;
  currentUser: User;
  expensesToday: number;
  onSelectInvoice: (sale: Sale) => void;
  onExpense: (input: { category: string; amount: number; note?: string }) => Promise<Expense>;
}) {
  const [reportRange, setReportRange] = useState<ReportRange>("today");
  const [customStart, setCustomStart] = useState(dateInputValue(new Date()));
  const [customEnd, setCustomEnd] = useState(dateInputValue(new Date()));
  const todayBounds = getReportBounds("today");
  const weekBounds = getReportBounds("week");
  const monthBounds = getReportBounds("month");
  const activeBounds =
    reportRange === "custom" ? getCustomReportBounds(customStart, customEnd) : getReportBounds(reportRange);
  const filteredSales = useMemo(
    () => data.recent_sales.filter((sale) => isWithinDateRange(sale.created_at, activeBounds.start, activeBounds.end)),
    [activeBounds.end, activeBounds.start, data.recent_sales]
  );
  const filteredActiveSales = useMemo(
    () => filteredSales.filter((sale) => isInvoiceActive(sale)),
    [filteredSales]
  );
  const bestSellers = useMemo(() => {
    const map = new Map<string, { name: string; qty: number; total: number }>();
    filteredActiveSales.forEach((sale) => {
      sale.items.forEach((item) => {
        const current = map.get(item.product_id) ?? { name: item.product_name, qty: 0, total: 0 };
        current.qty += item.quantity;
        current.total += item.line_total;
        map.set(item.product_id, current);
      });
    });
    return Array.from(map.entries())
      .map(([id, item]) => ({ id, ...item }))
      .sort((a, b) => b.total - a.total)
      .slice(0, 5);
  }, [filteredActiveSales]);

  const todaySales = sumSalesInRange(data.recent_sales, todayBounds.start, todayBounds.end);
  const weekSales = sumSalesInRange(data.recent_sales, weekBounds.start, weekBounds.end);
  const monthSales = sumSalesInRange(data.recent_sales, monthBounds.start, monthBounds.end);
  const filteredSalesTotal = filteredActiveSales.reduce((sum, sale) => sum + sale.total, 0);
  const filteredDiscounts = filteredActiveSales.reduce((sum, sale) => sum + sale.discount, 0);
  const filteredItems = filteredActiveSales.reduce(
    (sum, sale) => sum + sale.items.reduce((lineSum, item) => lineSum + item.quantity, 0),
    0
  );
  const canOpenInvoice = canManage(currentUser) || currentUser.role === "salesman";
  const inventoryValue =
    data.products.reduce((sum, item) => sum + item.cost * item.stock, 0) +
    data.raw_materials.reduce((sum, item) => sum + item.cost_per_unit * item.stock, 0);

  return (
    <section className="reports-layout">
      <div className="report-metrics">
        <MetricBlock label="Today sales" value={money.format(todaySales)} />
        <MetricBlock label="This week" value={money.format(weekSales)} />
        <MetricBlock label="This month" value={money.format(monthSales)} />
        <MetricBlock label="Expenses today" value={money.format(expensesToday)} />
      </div>

      <div className="table-panel report-filter-panel">
        <div className="section-heading">
          <div>
            <p className="eyebrow">Sales report</p>
            <h3>Date Filter</h3>
          </div>
          <CalendarDays size={20} />
        </div>
        <div className="report-filter-grid">
          <SegmentedControl
            value={reportRange}
            options={[
              { value: "today", label: "Today" },
              { value: "week", label: "This week" },
              { value: "month", label: "This month" },
              { value: "custom", label: "Custom" }
            ]}
            onChange={(value) => setReportRange(value as ReportRange)}
          />
          <div className="date-inputs">
            <label>
              From
              <input
                type="date"
                value={customStart}
                disabled={reportRange !== "custom"}
                onChange={(event) => setCustomStart(event.target.value)}
              />
            </label>
            <label>
              To
              <input
                type="date"
                value={customEnd}
                disabled={reportRange !== "custom"}
                onChange={(event) => setCustomEnd(event.target.value)}
              />
            </label>
          </div>
        </div>
        <div className="report-metrics compact">
          <MetricBlock label="Filtered sales" value={money.format(filteredSalesTotal)} />
          <MetricBlock label="Active invoices" value={String(filteredActiveSales.length)} />
          <MetricBlock label="Items sold" value={number.format(filteredItems)} />
          <MetricBlock label="Discounts" value={money.format(filteredDiscounts)} />
          <MetricBlock
            label="Average invoice"
            value={money.format(
              filteredActiveSales.length ? filteredSalesTotal / filteredActiveSales.length : 0
            )}
          />
          <MetricBlock label="Inventory value" value={money.format(inventoryValue)} />
        </div>
      </div>

      <div className="report-metrics">
        <MetricBlock label="Inventory value" value={money.format(inventoryValue)} />
        <MetricBlock label="Waste entries" value={String(data.waste_entries.length)} />
      </div>

      <div className="two-column">
        <div className="stack">
          <div className="table-panel">
            <div className="section-heading">
              <div>
                <p className="eyebrow">Sales</p>
                <h3>Invoices in selected range</h3>
              </div>
              <FileText size={20} />
            </div>
            <SimpleRows
              rows={filteredSales.map((sale) => ({
                id: sale.id,
                title: (sale.voided_at ? "VOID — " : "") + sale.invoice_no,
                meta: `${sale.payment_method} - ${formatDate(sale.created_at)}`,
                value: money.format(sale.total)
              }))}
              onSelectRow={
                canOpenInvoice
                  ? (id) => {
                      const s = data.recent_sales.find((r) => r.id === id);
                      if (s) onSelectInvoice(s);
                    }
                  : undefined
              }
            />
          </div>

          <div className="table-panel">
            <div className="section-heading">
              <div>
                <p className="eyebrow">Movement</p>
                <h3>Stock activity</h3>
              </div>
              <ClipboardList size={20} />
            </div>
            <SimpleRows
              rows={data.movements.map((movement) => ({
                id: movement.id,
                title: movement.item_name,
                meta: `${movement.reason} - ${movement.direction}`,
                value: number.format(movement.quantity)
              }))}
            />
          </div>
        </div>

        <div className="stack">
          <div className="table-panel">
            <div className="section-heading">
              <div>
                <p className="eyebrow">Performance</p>
                <h3>Best sellers</h3>
              </div>
            </div>
            <SimpleRows
              rows={bestSellers.map((item) => ({
                id: item.id,
                title: item.name,
                meta: `${number.format(item.qty)} sold`,
                value: money.format(item.total)
              }))}
            />
          </div>

          <ExpenseForm onSubmit={onExpense} />

          <div className="table-panel">
            <div className="section-heading">
              <div>
                <p className="eyebrow">Losses</p>
                <h3>Waste log</h3>
              </div>
            </div>
            <SimpleRows
              rows={data.waste_entries.map((entry) => ({
                id: entry.id,
                title: entry.item_name,
                meta: entry.reason,
                value: money.format(entry.cost_loss)
              }))}
            />
          </div>
        </div>
      </div>
    </section>
  );
}

function ExpenseForm({ onSubmit }: { onSubmit: (input: { category: string; amount: number; note?: string }) => Promise<Expense> }) {
  const [category, setCategory] = useState("Utilities");
  const [amount, setAmount] = useState(0);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      await onSubmit({ category, amount, note });
      setAmount(0);
      setNote("");
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className="form-panel compact-form" onSubmit={submit}>
      <div className="section-heading">
        <div>
          <p className="eyebrow">Cash flow</p>
          <h3>Add Expense</h3>
        </div>
      </div>
      <label>
        Category
        <select value={category} onChange={(event) => setCategory(event.target.value)}>
          <option>Rent</option>
          <option>Salaries</option>
          <option>Utilities</option>
          <option>Packaging</option>
          <option>Maintenance</option>
        </select>
      </label>
      <label>
        Amount
        <input type="number" min="0" value={amount} onChange={(event) => setAmount(Number(event.target.value))} />
      </label>
      <label>
        Note
        <input value={note} onChange={(event) => setNote(event.target.value)} placeholder="Optional" />
      </label>
      <button className="secondary-action" disabled={busy || amount <= 0}>
        {busy ? "Saving..." : "Record Expense"}
      </button>
    </form>
  );
}

function SettingsView({
  actor,
  onNotice
}: {
  actor: ActorInput;
  onNotice: (n: Notice) => void;
}) {
  const [paths, setPaths] = useState<{ database_path: string; backups_folder: string } | null>(null);
  const [backups, setBackups] = useState<BackupListItem[]>([]);
  const [gDrive, setGDrive] = useState<GoogleDriveStatus | null>(null);
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);

  async function load() {
    setLoading(true);
    try {
      const [p, list, gd] = await Promise.all([
        getBackupPaths({ actor }),
        listBackupFiles({ actor }),
        getGoogleDriveStatus({ actor })
      ]);
      setPaths(p);
      setBackups(list);
      setGDrive(gd);
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
  }, [actor.user_id, actor.role]);

  async function onBackupNow() {
    setBusy("backup");
    try {
      const r = await createBackupFile({ actor });
      onNotice({ kind: "success", message: `Backup saved: ${r.filename} (${formatFileSize(r.bytes)})` });
      await load();
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  async function onExport() {
    const defaultPath = `bakery-pos-backup-${new Date().toISOString().slice(0, 19).replace(/[T:]/g, "-")}.sqlite`;
    const dest = await save({
      title: "Export database backup",
      defaultPath,
      filters: [{ name: "SQLite database", extensions: ["sqlite", "db"] }]
    });
    if (dest == null) return;
    setBusy("export");
    try {
      const r = await exportBackupToPath({ actor, dest_path: dest });
      onNotice({ kind: "success", message: `Exported to ${r.filename} (${formatFileSize(r.bytes)})` });
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  async function onRestoreFromFile() {
    const picked = await open({
      title: "Choose a Bakery POS .sqlite backup",
      filters: [{ name: "SQLite", extensions: ["sqlite", "db"] }],
      multiple: false
    });
    const file = Array.isArray(picked) ? picked[0] : picked;
    if (file == null) return;
    if (
      !window.confirm(
        "Restore will replace the live database on this device with the selected file. A backup in the app backups folder is recommended first. Users may need to sign in again. Continue?"
      )
    ) {
      return;
    }
    setBusy("restore");
    try {
      await restoreFromBackupPath({ actor, source_path: file });
      onNotice({ kind: "success", message: "Database restored. Reloading…" });
      window.setTimeout(() => window.location.reload(), 500);
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  async function onRestoreListItem(path: string, filename: string) {
    if (
      !window.confirm(
        `Replace the live database with this backup?\n\n${filename}\n\nA manual backup of the current state is recommended first. Continue?`
      )
    ) {
      return;
    }
    setBusy("restore");
    try {
      await restoreFromBackupPath({ actor, source_path: path });
      onNotice({ kind: "success", message: "Database restored. Reloading…" });
      window.setTimeout(() => window.location.reload(), 500);
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  async function onSaveGoogleCreds() {
    setBusy("gdcreds");
    try {
      await setGoogleOauthClient({ actor, client_id: clientId, client_secret: clientSecret });
      onNotice({ kind: "success", message: "Google OAuth credentials stored on this device." });
      setClientSecret("");
      await load();
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  async function onGoogleConnect() {
    setBusy("gdconnect");
    try {
      const msg = await googleDriveConnect({ actor });
      onNotice({ kind: "success", message: msg });
      await load();
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  async function onGoogleBackupNow() {
    setBusy("gdbackup");
    try {
      const name = await googleDriveBackupNow({ actor });
      onNotice({ kind: "success", message: `Uploaded to Google Drive: ${name}` });
      await load();
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  async function onGoogleDisconnect() {
    if (!window.confirm("Disconnect Google and stop cloud backups? Local backups are unchanged.")) return;
    setBusy("gddisc");
    try {
      await googleDriveDisconnect({ actor });
      onNotice({ kind: "success", message: "Google account disconnected for this app." });
      await load();
    } catch (error) {
      onNotice({ kind: "error", message: getErrorMessage(error) });
    } finally {
      setBusy(null);
    }
  }

  return (
    <section className="settings-layout">
      <div className="table-panel">
        <div className="section-heading">
          <div>
            <p className="eyebrow">Data safety</p>
            <h3>Backups and restore</h3>
          </div>
          <Database size={22} />
        </div>
        <p className="backup-lede">
          The app keeps a rolling store of <strong>SQLite</strong> files under the backups folder. On each launch, a new
          automatic backup is created if the last one is older than <strong>24 hours</strong> (keeps up to{" "}
          <strong>20</strong> files). Admin only.
        </p>
        {loading ? (
          <p className="muted">Loading paths…</p>
        ) : paths ? (
          <div className="backup-paths">
            <div>
              <span className="eyebrow">Active database</span>
              <code className="path-line">{paths.database_path}</code>
            </div>
            <div>
              <span className="eyebrow">Local backups folder</span>
              <code className="path-line">{paths.backups_folder}</code>
            </div>
          </div>
        ) : null}
        <div className="backup-actions">
          <button type="button" className="primary-action" disabled={!!busy} onClick={onBackupNow}>
            {busy === "backup" ? "Working…" : "Backup now"}
          </button>
          <button type="button" className="secondary-action" disabled={!!busy} onClick={onExport}>
            {busy === "export" ? "Exporting…" : "Export to file…"}
          </button>
          <button
            type="button"
            className="secondary-action danger-ghost"
            disabled={!!busy}
            onClick={onRestoreFromFile}
          >
            {busy === "restore" ? "Restoring…" : "Restore from file…"}
          </button>
        </div>
        <div className="section-heading with-gap">
          <div>
            <p className="eyebrow">On this device</p>
            <h4>Recent backup files</h4>
          </div>
          <button type="button" className="icon-button" title="Refresh list" onClick={load} disabled={loading || !!busy}>
            <RefreshCw size={16} className={loading ? "spin" : ""} />
          </button>
        </div>
        {backups.length === 0 && !loading ? (
          <p className="muted">No files in the backups folder yet. Use Backup now to create one.</p>
        ) : (
          <div className="data-table backup-table">
            <table>
              <thead>
                <tr>
                  <th>File</th>
                  <th>Size</th>
                  <th>Modified (UTC)</th>
                  <th>Restore</th>
                </tr>
              </thead>
              <tbody>
                {backups.map((b) => (
                  <tr key={b.path}>
                    <td>
                      <code className="filename-cell">{b.filename}</code>
                    </td>
                    <td>{formatFileSize(b.bytes)}</td>
                    <td>{new Date(b.modified).toLocaleString()}</td>
                    <td>
                      <button
                        type="button"
                        className="secondary-action small"
                        disabled={!!busy}
                        onClick={() => onRestoreListItem(b.path, b.filename)}
                      >
                        Use this
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      <div className="table-panel">
        <div className="section-heading">
          <div>
            <p className="eyebrow">Cloud</p>
            <h3>Google Drive backup</h3>
          </div>
          <Cloud size={22} />
        </div>
        <p className="backup-lede">
          Add a <strong>Desktop</strong> OAuth client in Google Cloud, enable the <strong>Google Drive API</strong>, and
          set the redirect URI to <code className="path-line">http://127.0.0.1:53421/</code>. The app uses the{" "}
          <code>drive.file</code> scope (files the app creates). Backups go to a folder named{" "}
          <strong>Bakery POS Backups</strong>. Optional: set <code>BAKERY_GOOGLE_OAUTH_CLIENT_ID</code> and{" "}
          <code>BAKERY_GOOGLE_OAUTH_CLIENT_SECRET</code> in the environment to avoid storing them in the database.
        </p>
        {gDrive == null && !loading ? (
          <p className="muted">Could not load Google Drive status.</p>
        ) : (
          <>
            <div className="backup-paths">
              <div>
                <span className="eyebrow">Connection</span>
                <p className="muted" style={{ margin: "0.25rem 0 0" }}>
                  {gDrive?.connected ? "Connected (refresh token saved)" : "Not connected"}
                </p>
                {gDrive?.last_backup ? (
                  <p className="muted" style={{ margin: "0.25rem 0 0" }}>
                    Last upload: {new Date(gDrive.last_backup).toLocaleString()}
                  </p>
                ) : null}
                {gDrive?.has_client_in_env ? (
                  <p className="muted" style={{ margin: "0.35rem 0 0" }}>
                    Using OAuth client from environment (not the fields below).
                  </p>
                ) : gDrive?.has_client_in_db ? (
                  <p className="muted" style={{ margin: "0.35rem 0 0" }}>
                    Client ID/secret are saved locally (secret field stays empty until you re-enter it).
                  </p>
                ) : null}
              </div>
            </div>
            <div className="settings-grid" style={{ marginTop: "0.75rem" }}>
              <label>
                Google OAuth client ID
                <input
                  value={clientId}
                  onChange={(e) => setClientId(e.target.value)}
                  disabled={gDrive?.has_client_in_env || busy !== null}
                  placeholder="e.g. xxx.apps.googleusercontent.com"
                />
              </label>
              <label>
                Google OAuth client secret
                <input
                  type="password"
                  value={clientSecret}
                  onChange={(e) => setClientSecret(e.target.value)}
                  autoComplete="off"
                  disabled={gDrive?.has_client_in_env || busy !== null}
                  placeholder="Leave blank to keep existing"
                />
              </label>
            </div>
            <div className="backup-actions" style={{ marginTop: "0.5rem" }}>
              <button
                type="button"
                className="secondary-action"
                disabled={!!busy || gDrive?.has_client_in_env}
                onClick={onSaveGoogleCreds}
              >
                {busy === "gdcreds" ? "Saving…" : "Save OAuth credentials"}
              </button>
              <button
                type="button"
                className="primary-action"
                disabled={!!busy}
                onClick={onGoogleConnect}
              >
                {busy === "gdconnect" ? "Complete sign-in in browser…" : "Connect Google account"}
              </button>
              <button type="button" className="secondary-action" disabled={!!busy} onClick={onGoogleBackupNow}>
                {busy === "gdbackup" ? "Uploading…" : "Back up to Drive now"}
              </button>
              <button
                type="button"
                className="secondary-action danger-ghost"
                disabled={!gDrive?.connected || !!busy}
                onClick={onGoogleDisconnect}
              >
                {busy === "gddisc" ? "…" : "Disconnect Google"}
              </button>
            </div>
            <label className="compact-input" style={{ display: "flex", alignItems: "center", gap: "0.5rem", marginTop: "0.75rem" }}>
              <input
                type="checkbox"
                checked={gDrive?.auto_backup ?? false}
                disabled={!gDrive?.connected || !!busy}
                onChange={async (e) => {
                  try {
                    await setGoogleDriveAuto({ actor, enabled: e.target.checked });
                    await load();
                  } catch (err) {
                    onNotice({ kind: "error", message: getErrorMessage(err) });
                  }
                }}
              />
              <span>Auto backup to Google Drive (after sign-in, at most every 6 hours, when the app is open)</span>
            </label>
          </>
        )}
      </div>

      <div className="table-panel">
        <div className="section-heading">
          <div>
            <p className="eyebrow">Business setup</p>
            <h3>Bakery Profile</h3>
          </div>
        </div>
        <div className="settings-grid">
          <label>
            Bakery name
            <input defaultValue="Yasir Bakery" />
          </label>
          <label>
            Invoice footer
            <input defaultValue="Thank you for shopping with us" />
          </label>
          <label>
            Currency
            <input defaultValue="PKR" />
          </label>
          <label>
            Language
            <select defaultValue="en">
              <option value="en">English</option>
              <option value="ur">Urdu</option>
            </select>
          </label>
          <label>
            Thermal printer width
            <select defaultValue="80">
              <option value="80">80mm</option>
              <option value="58">58mm</option>
              <option value="a4">A4</option>
            </select>
          </label>
        </div>
      </div>

      <div className="table-panel">
        <div className="section-heading">
          <div>
            <p className="eyebrow">Next modules</p>
            <h3>Roadmap</h3>
          </div>
        </div>
        <div className="roadmap">
          <span>Custom cake orders with advance tracking</span>
          <span>Cloud sync and multi-branch reporting</span>
        </div>
      </div>
    </section>
  );
}

function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function InvoiceModal({
  invoice,
  onClose,
  currentUser,
  onVoided
}: {
  invoice: Sale;
  onClose: () => void;
  currentUser: User | null;
  onVoided: () => Promise<void>;
}) {
  const [voidOpen, setVoidOpen] = useState(false);
  const [voidReason, setVoidReason] = useState("");
  const [voidBusy, setVoidBusy] = useState(false);
  const canVoid = Boolean(currentUser && canManage(currentUser) && isInvoiceActive(invoice));

  async function submitVoid() {
    if (!currentUser) return;
    setVoidBusy(true);
    try {
      await voidInvoice({
        actor: { user_id: currentUser.id, role: currentUser.role },
        sale_id: invoice.id,
        reason: voidReason.trim() || undefined
      });
      setVoidOpen(false);
      setVoidReason("");
      await onVoided();
    } catch (error) {
      window.alert(getErrorMessage(error));
    } finally {
      setVoidBusy(false);
    }
  }

  return (
    <div className="modal-backdrop">
      <div className="invoice-modal">
        <div className="modal-actions no-print">
          <button type="button" className="secondary-action" onClick={onClose}>
            Close
          </button>
          {canVoid && (
            <button
              type="button"
              className="secondary-action danger-ghost"
              onClick={() => (voidOpen ? setVoidOpen(false) : setVoidOpen(true))}
            >
              {voidOpen ? "Cancel void" : "Void invoice"}
            </button>
          )}
          <button type="button" className="primary-action" onClick={() => window.print()}>
            <Printer size={18} />
            Print Invoice
          </button>
        </div>
        {canVoid && voidOpen && (
          <div className="void-invoice-panel no-print">
            <label>
              Reason (optional, stored on the voided record)
              <textarea
                value={voidReason}
                onChange={(e) => setVoidReason(e.target.value)}
                rows={2}
                placeholder="e.g. Customer return, pricing error"
              />
            </label>
            <button type="button" className="primary-action" disabled={voidBusy} onClick={submitVoid}>
              {voidBusy ? "Voiding…" : "Confirm void"}
            </button>
          </div>
        )}
        <InvoiceDocument invoice={invoice} />
      </div>
    </div>
  );
}

function EditModal({
  title,
  children,
  onClose
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
}) {
  return (
    <div className="modal-backdrop">
      <div className="edit-modal">
        <div className="modal-actions">
          <strong>{title}</strong>
          <button className="icon-button" onClick={onClose} title="Close">
            <X size={16} />
          </button>
        </div>
        {children}
      </div>
    </div>
  );
}

function InvoiceDocument({ invoice }: { invoice: Sale }) {
  return (
    <article className="invoice-document">
      {invoice.voided_at && (
        <div className="void-banner">
          <strong>VOID</strong>
          <span>
            {invoice.voided_by ? ` by ${invoice.voided_by}` : ""}
            {invoice.voided_at ? ` · ${formatDate(invoice.voided_at)}` : ""}
            {invoice.void_reason ? ` · ${invoice.void_reason}` : ""}
          </span>
        </div>
      )}
      <header>
        <div className="invoice-logo">BP</div>
        <div>
          <h2>Yasir Bakery</h2>
          <p>Fresh cakes, breads, pastries</p>
          <p>Phone: 0300-0000000</p>
        </div>
      </header>

      <div className="invoice-meta">
        <span>Invoice</span>
        <strong>{invoice.invoice_no}</strong>
        <span>Date</span>
        <strong>{formatDate(invoice.created_at)}</strong>
        <span>Payment</span>
        <strong>{invoice.payment_method}</strong>
        {invoice.customer_name && (
          <>
            <span>Customer</span>
            <strong>{invoice.customer_name}</strong>
          </>
        )}
      </div>

      <table className="invoice-table">
        <thead>
          <tr>
            <th>Item</th>
            <th>Qty</th>
            <th>Rate</th>
            <th>Disc.</th>
            <th>Total</th>
          </tr>
        </thead>
        <tbody>
          {invoice.items.map((item) => (
            <tr key={`${invoice.id}-${item.product_id}`}>
              <td>{item.product_name}</td>
              <td>{number.format(item.quantity)}</td>
              <td>{money.format(item.unit_price)}</td>
              <td>{money.format(item.discount)}</td>
              <td>{money.format(item.line_total)}</td>
            </tr>
          ))}
        </tbody>
      </table>

      <div className="invoice-totals">
        <span>Subtotal</span>
        <strong>{money.format(invoice.subtotal)}</strong>
        <span>Discount</span>
        <strong>{money.format(invoice.discount)}</strong>
        <span>Total</span>
        <strong>{money.format(invoice.total)}</strong>
      </div>

      <footer>Thank you for shopping with us.</footer>
    </article>
  );
}

function SegmentedControl({
  value,
  options,
  onChange
}: {
  value: string;
  options: Array<{ value: string; label: string }>;
  onChange: (value: string) => void;
}) {
  return (
    <div className="segmented">
      {options.map((option) => (
        <button
          type="button"
          key={option.value}
          className={value === option.value ? "selected" : ""}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

function MetricBlock({ label, value }: { label: string; value: string }) {
  return (
    <div className="metric-block">
      <span>{label}</span>
      <strong>{value}</strong>
    </div>
  );
}

function SimpleRows({
  rows,
  onSelectRow
}: {
  rows: Array<{ id: string; title: string; meta: string; value: string }>;
  onSelectRow?: (id: string) => void;
}) {
  if (rows.length === 0) return <div className="empty-state">No records yet.</div>;

  return (
    <div className="simple-rows">
      {rows.map((row) => {
        const body = (
          <>
            <div>
              <strong>{row.title}</strong>
              <span>{row.meta}</span>
            </div>
            <b>{row.value}</b>
          </>
        );
        if (onSelectRow) {
          return (
            <button type="button" className="simple-row simple-row-click" key={row.id} onClick={() => onSelectRow(row.id)}>
              {body}
            </button>
          );
        }
        return (
          <div className="simple-row" key={row.id}>
            {body}
          </div>
        );
      })}
    </div>
  );
}

function isToday(value: string) {
  const input = new Date(value);
  const today = new Date();
  return (
    input.getFullYear() === today.getFullYear() &&
    input.getMonth() === today.getMonth() &&
    input.getDate() === today.getDate()
  );
}

function formatDate(value: string) {
  return new Intl.DateTimeFormat("en-PK", {
    dateStyle: "medium",
    timeStyle: "short"
  }).format(new Date(value));
}

function dateInputValue(date: Date) {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

function startOfDay(date: Date) {
  const next = new Date(date);
  next.setHours(0, 0, 0, 0);
  return next;
}

function endOfDay(date: Date) {
  const next = new Date(date);
  next.setHours(23, 59, 59, 999);
  return next;
}

function getReportBounds(range: ReportRange) {
  const now = new Date();
  if (range === "week") {
    const start = startOfDay(now);
    const day = start.getDay();
    const mondayOffset = day === 0 ? -6 : 1 - day;
    start.setDate(start.getDate() + mondayOffset);
    return { start, end: endOfDay(now) };
  }

  if (range === "month") {
    return { start: new Date(now.getFullYear(), now.getMonth(), 1), end: endOfDay(now) };
  }

  return { start: startOfDay(now), end: endOfDay(now) };
}

function getCustomReportBounds(startValue: string, endValue: string) {
  const start = startValue ? startOfDay(new Date(`${startValue}T00:00:00`)) : startOfDay(new Date());
  const end = endValue ? endOfDay(new Date(`${endValue}T00:00:00`)) : endOfDay(start);
  if (start > end) {
    return { start: startOfDay(end), end: endOfDay(start) };
  }
  return { start, end };
}

function isWithinDateRange(value: string, start: Date, end: Date) {
  const date = new Date(value);
  return date >= start && date <= end;
}

function sumSalesInRange(sales: Sale[], start: Date, end: Date) {
  return sales
    .filter((sale) => isInvoiceActive(sale) && isWithinDateRange(sale.created_at, start, end))
    .reduce((sum, sale) => sum + sale.total, 0);
}

function roundQty(value: number, unitType: string) {
  if (unitType === "g") {
    return Math.max(1, Math.round(value));
  }
  return Math.max(0.001, Math.round(value * 1000) / 1000);
}

function getErrorMessage(error: unknown) {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "Something went wrong";
}

export default App;
