import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import type { AdminStats } from "../lib/types";
import { useAuth } from "../lib/auth";
import { BrandMark } from "../components/BrandMark";
import { RolePanel } from "./RolePanel";
import { UserPanel } from "./UserPanel";
import { AiPanel } from "./AiPanel";
import { DatabasePanel } from "./DatabasePanel";
import { GuidePanel } from "./GuidePanel";

type Tab = "ringkasan" | "basis-data" | "model" | "peran" | "pengguna" | "panduan";

interface MenuItem {
  id: Tab;
  label: string;
  title: string;
  icon: React.ReactNode;
}

function Icon({ path, className = "h-[1.125rem] w-[1.125rem]" }: { path: string; className?: string }) {
  return (
    <svg viewBox="0 0 20 20" fill="none" aria-hidden="true" className={className}>
      <path d={path} stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

const MENU_UTAMA: MenuItem[] = [
  { id: "ringkasan", label: "Dashboard", title: "Dashboard Overview", icon: <Icon path="M3.5 12.5V16h13v-3.5M5.5 10V4h3.5v6h2V6.5H14V10" /> },
  { id: "basis-data", label: "Management Database", title: "Management Database", icon: <Icon path="M4 5.5c0-1 2.7-1.8 6-1.8s6 .8 6 1.8-2.7 1.8-6 1.8-6-.8-6-1.8Zm0 0v9c0 1 2.7 1.8 6 1.8s6-.8 6-1.8v-9M4 10c0 1 2.7 1.8 6 1.8s6-.8 6-1.8" /> },
  { id: "model", label: "Management AI", title: "Management AI", icon: <Icon path="M10 3.2 11.7 7l3.8 1.7-3.8 1.7L10 14.2 8.3 10.4 4.5 8.7 8.3 7 10 3.2ZM15.2 13l.7 1.5 1.5.7-1.5.7-.7 1.5-.7-1.5-1.5-.7 1.5-.7.7-1.5Z" /> },
  { id: "peran", label: "Management Role", title: "Management Role", icon: <Icon path="M10 2.8 15.5 4.8v4.4c0 3.5-2.3 6.1-5.5 7.3-3.2-1.2-5.5-3.8-5.5-7.3V4.8L10 2.8Zm-2 6.9 1.4 1.4 2.8-2.8" /> },
  { id: "pengguna", label: "Management User", title: "Management User", icon: <Icon path="M7.5 9.2a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4Zm-4.7 6.3c0-2.3 2-4 4.7-4 1 0 1.9.2 2.6.6m3.4.1a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm3.3 3.3c0-1.7-1.4-3-3.3-3s-3.3 1.3-3.3 3" /> },
];

const MENU_LAINNYA: MenuItem[] = [
  { id: "panduan", label: "Panduan Admin", title: "Panduan Admin", icon: <Icon path="M4 4.5c0-.6.5-1 1-1h4.2c.8 0 1.5.3 2 .8.5-.5 1.2-.8 2-.8H17.5v11h-4.3c-.8 0-1.5.3-2 .8-.5-.5-1.2-.8-2-.8H4v-10Zm6 1.2v10" /> },
];

const QUICK_LINKS: { id: Tab; label: string; hint: string; icon: React.ReactNode }[] = [
  { id: "pengguna", label: "Kelola Users", hint: "Akun dan akses model", icon: <Icon path="M7.5 9.2a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4Zm-4.7 6.3c0-2.3 2-4 4.7-4s4.7 1.7 4.7 4m2.3-9.4a2 2 0 0 1 0 3.8m2.8 5.2c0-1.6-1.2-2.9-2.8-3.2" /> },
  { id: "peran", label: "Kelola Roles", hint: "Peran dan izin tabel", icon: <Icon path="M10 2.8 15.5 4.8v4.4c0 3.5-2.3 6.1-5.5 7.3-3.2-1.2-5.5-3.8-5.5-7.3V4.8L10 2.8Zm-2 6.9 1.4 1.4 2.8-2.8" /> },
  { id: "basis-data", label: "Kelola Database", hint: "Koneksi sumber data", icon: <Icon path="M4 5.5c0-1 2.7-1.8 6-1.8s6 .8 6 1.8-2.7 1.8-6 1.8-6-.8-6-1.8Zm0 0v9c0 1 2.7 1.8 6 1.8s6-.8 6-1.8v-9M4 10c0 1 2.7 1.8 6 1.8s6-.8 6-1.8" /> },
  { id: "model", label: "Kelola AI", hint: "Penyedia, model, kunci", icon: <Icon path="M10 3.2 11.7 7l3.8 1.7-3.8 1.7L10 14.2 8.3 10.4 4.5 8.7 8.3 7 10 3.2Z" /> },
];

function StatCard({ label, value, hint, icon }: { label: string; value: number | undefined; hint: string; icon: React.ReactNode }) {
  return (
    <div className="glass-card stat-card">
      <div className="stat-icon" style={{ background: "rgba(37,99,235,0.12)", borderColor: "rgba(37,99,235,0.22)" }}>
        <span style={{ color: "#2563eb" }}>{icon}</span>
      </div>
      <div className="stat-body">
        <span className="stat-label">{label}</span>
        <h2 className="stat-value">{value === undefined ? "…" : value.toLocaleString("id-ID")}</h2>
        <p style={{ fontSize: "0.75rem", color: "var(--color-faint)", marginTop: "4px" }}>{hint}</p>
      </div>
    </div>
  );
}

function DashboardTab({ onNavigate }: { onNavigate: (tab: Tab) => void }) {
  const { user } = useAuth();
  const firstName = user?.name?.split(/\s+/)[0] ?? "Admin";
  const stats = useQuery({ queryKey: ["admin", "stats"], queryFn: () => api<AdminStats>("/admin/stats") });

  return (
    <div>
      {stats.isError && (
        <p className="rounded-xl bg-danger-soft px-3.5 py-2.5 text-[0.875rem] text-danger">
          {(stats.error as Error).message}
        </p>
      )}

      <div className="stats-grid">
        <StatCard label="Total Users" value={stats.data?.users} hint="Akun yang bisa masuk" icon={<Icon path="M7.5 9.2a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4Zm-4.7 6.3c0-2.3 2-4 4.7-4s4.7 1.7 4.7 4m2.3-9.4a2 2 0 0 1 0 3.8m2.8 5.2c0-1.6-1.2-2.9-2.8-3.2" className="h-5 w-5" />} />
        <StatCard label="Percakapan" value={stats.data?.sessions} hint="Sesi obrolan tersimpan" icon={<Icon path="M4 5.2c0-.7.5-1.2 1.2-1.2h9.6c.7 0 1.2.5 1.2 1.2v7.2c0 .7-.5 1.2-1.2 1.2H8.2L4.8 16v-2.4h-.1c-.4 0-.7-.6-.7-1.2V5.2Z" className="h-5 w-5" />} />
        <StatCard label="Pesan Tersimpan" value={stats.data?.messages} hint="Tanya jawab tercatat" icon={<Icon path="M4 5h12M4 10h9M4 15h10" className="h-5 w-5" />} />
        <StatCard label="Total Databases" value={stats.data?.databases} hint="Koneksi sumber data" icon={<Icon path="M4 5.5c0-1 2.7-1.8 6-1.8s6 .8 6 1.8-2.7 1.8-6 1.8-6-.8-6-1.8Zm0 0v9c0 1 2.7 1.8 6 1.8s6-.8 6-1.8v-9M4 10c0 1 2.7 1.8 6 1.8s6-.8 6-1.8" className="h-5 w-5" />} />
        <StatCard label="Model AI" value={stats.data?.ai_models} hint="Model yang aktif" icon={<Icon path="M10 3.2 11.7 7l3.8 1.7-3.8 1.7L10 14.2 8.3 10.4 4.5 8.7 8.3 7 10 3.2Z" className="h-5 w-5" />} />
      </div>

      <div className="glass-card welcome-card">
        <div style={{ display: "flex", alignItems: "center", gap: "14px", marginBottom: "1rem" }}>
          <div style={{ width: "44px", height: "44px", background: "linear-gradient(135deg,#2563eb,#1d4ed8)", borderRadius: "12px", display: "flex", alignItems: "center", justifyContent: "center", boxShadow: "0 4px 12px rgba(37,99,235,0.35)" }}>
            <svg viewBox="0 0 20 20" fill="none" style={{ width: "20px", height: "20px" }}>
              <path d="M10 2.5 17 6v8l-7 3.5L3 14V6l7-3.5Z" stroke="#fff" strokeWidth="1.6" strokeLinejoin="round" />
            </svg>
          </div>
          <div>
            <h3>Selamat datang, {firstName}!</h3>
            <p style={{ color: "var(--color-muted)", fontSize: "0.85rem", marginTop: "2px" }}>Kelola darkotech AI melalui panel administrasi</p>
          </div>
        </div>
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(200px, 1fr))", gap: "12px" }}>
          {QUICK_LINKS.map((item) => (
            <button key={item.id} type="button" onClick={() => onNavigate(item.id)} className="quick-link">
              {item.icon} <span>{item.label}</span>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

export function AdminPage({ onBack }: { onBack: () => void }) {
  const { user, signOut } = useAuth();
  const [tab, setTab] = useState<Tab>("ringkasan");
  const [navOpen, setNavOpen] = useState(false);

  const allMenus = [...MENU_UTAMA, ...MENU_LAINNYA];
  const active = allMenus.find((item) => item.id === tab) ?? MENU_UTAMA[0];

  function select(next: Tab) {
    setTab(next);
    setNavOpen(false);
  }

  function renderNavItem(item: MenuItem) {
    const isActive = tab === item.id;
    return (
      <li key={item.id}>
        <button type="button" onClick={() => select(item.id)} className={`admin-nav-item ${isActive ? "active" : ""}`}>
          {item.icon}
          <span>{item.label}</span>
        </button>
      </li>
    );
  }

  return (
    <div className="admin-shell">
      {navOpen && (
        <div className="fixed inset-0 z-30 bg-slate-900/40 lg:hidden" onClick={() => setNavOpen(false)} aria-hidden="true" />
      )}

      <aside className={`admin-sidebar ${navOpen ? "active" : ""}`}>
        <div className="admin-sidebar-brand">
          <BrandMark className="h-[42px] w-[42px]" />
          <div>
            <div className="admin-sidebar-brand-text">darkotech AI</div>
            <div className="admin-sidebar-brand-sub">Admin Panel</div>
          </div>
        </div>

        <p className="admin-nav-label">Menu Utama</p>
        <ul className="admin-nav">{MENU_UTAMA.map(renderNavItem)}</ul>

        <div className="admin-nav-divider" />
        <p className="admin-nav-label">Lainnya</p>
        <ul className="admin-nav">
          {MENU_LAINNYA.map(renderNavItem)}
          <li>
            <button type="button" onClick={onBack} className="admin-nav-item">
              <Icon path="M4 5.2c0-.7.5-1.2 1.2-1.2h9.6c.7 0 1.2.5 1.2 1.2v7.2c0 .7-.5 1.2-1.2 1.2H8.2L4.8 16v-2.4h-.1c-.4 0-.7-.6-.7-1.2V5.2Z" />
              <span>Kembali ke Chatbot</span>
            </button>
          </li>
        </ul>

        <div className="admin-nav-divider" />
        <button type="button" onClick={signOut} className="admin-logout">
          <Icon path="M7.5 3.5H5A1.5 1.5 0 0 0 3.5 5v10A1.5 1.5 0 0 0 5 16.5h2.5M13 6.5l3.5 3.5-3.5 3.5M16.5 10H8" />
          <span>Logout</span>
        </button>
      </aside>

      <div className="admin-main">
        <header className="admin-top-header">
          <div className="admin-top-header-left">
            <button type="button" onClick={() => setNavOpen(true)} className="btn-quiet lg:hidden" aria-label="Buka menu admin">
              <Icon path="M3 5h14M3 10h14M3 15h14" className="h-5 w-5" />
            </button>
            <div className="admin-top-header-title">
              <h1>{active.title}</h1>
              <p>darkotech AI Management System</p>
            </div>
          </div>
          <div className="admin-user-chip">
            <BrandMark className="h-6 w-6" />
            <span>{user?.name ?? "Admin"}</span>
            <span className="chip chip-accent">{user?.is_super_admin ? "Admin utama" : "Admin"}</span>
          </div>
        </header>

        <div className="admin-content">
          {tab === "ringkasan" && <DashboardTab onNavigate={select} />}
          {tab === "basis-data" && <DatabasePanel />}
          {tab === "model" && <AiPanel />}
          {tab === "peran" && <RolePanel />}
          {tab === "pengguna" && <UserPanel />}
          {tab === "panduan" && <GuidePanel />}
        </div>
      </div>
    </div>
  );
}
