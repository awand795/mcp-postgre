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
  iconClass: string;
  icon: React.ReactNode;
}

function Icon({ path, className = "h-[1.125rem] w-[1.125rem]" }: { path: string; className?: string }) {
  return (
    <svg viewBox="0 0 20 20" fill="none" aria-hidden="true" className={className}>
      <path
        d={path}
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

/* Urutan menu mengikuti sidebar Laravel: Dashboard, Database, AI, Role, User, Panduan. */
const MENU_UTAMA: MenuItem[] = [
  {
    id: "ringkasan",
    label: "Dashboard",
    title: "Dashboard Overview",
    iconClass: "text-blue-600",
    icon: <Icon path="M3.5 12.5V16h13v-3.5M5.5 10V4h3.5v6h2V6.5H14V10" />,
  },
  {
    id: "basis-data",
    label: "Management Database",
    title: "Management Database",
    iconClass: "text-emerald-600",
    icon: (
      <Icon path="M4 5.5c0-1 2.7-1.8 6-1.8s6 .8 6 1.8-2.7 1.8-6 1.8-6-.8-6-1.8Zm0 0v9c0 1 2.7 1.8 6 1.8s6-.8 6-1.8v-9M4 10c0 1 2.7 1.8 6 1.8s6-.8 6-1.8" />
    ),
  },
  {
    id: "model",
    label: "Management AI",
    title: "Management AI",
    iconClass: "text-violet-600",
    icon: (
      <Icon path="M10 3.2 11.7 7l3.8 1.7-3.8 1.7L10 14.2 8.3 10.4 4.5 8.7 8.3 7 10 3.2ZM15.2 13l.7 1.5 1.5.7-1.5.7-.7 1.5-.7-1.5-1.5-.7 1.5-.7.7-1.5Z" />
    ),
  },
  {
    id: "peran",
    label: "Management Role",
    title: "Management Role",
    iconClass: "text-amber-600",
    icon: (
      <Icon path="M10 2.8 15.5 4.8v4.4c0 3.5-2.3 6.1-5.5 7.3-3.2-1.2-5.5-3.8-5.5-7.3V4.8L10 2.8Zm-2 6.9 1.4 1.4 2.8-2.8" />
    ),
  },
  {
    id: "pengguna",
    label: "Management User",
    title: "Management User",
    iconClass: "text-rose-600",
    icon: (
      <Icon path="M7.5 9.2a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4Zm-4.7 6.3c0-2.3 2-4 4.7-4 1 0 1.9.2 2.6.6m3.4.1a2 2 0 1 0 0-4 2 2 0 0 0 0 4Zm3.3 3.3c0-1.7-1.4-3-3.3-3s-3.3 1.3-3.3 3" />
    ),
  },
];

const MENU_LAINNYA: MenuItem[] = [
  {
    id: "panduan",
    label: "Panduan Admin",
    title: "Panduan Admin",
    iconClass: "text-sky-600",
    icon: (
      <Icon path="M4 4.5c0-.6.5-1 1-1h4.2c.8 0 1.5.3 2 .8.5-.5 1.2-.8 2-.8H17.5v11h-4.3c-.8 0-1.5.3-2 .8-.5-.5-1.2-.8-2-.8H4v-10Zm6 1.2v10" />
    ),
  },
];

const QUICK_LINKS: { id: Tab; label: string; hint: string; iconClass: string; icon: React.ReactNode }[] = [
  {
    id: "pengguna",
    label: "Kelola Users",
    hint: "Akun dan akses model",
    iconClass: "text-rose-600",
    icon: <Icon path="M7.5 9.2a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4Zm-4.7 6.3c0-2.3 2-4 4.7-4s4.7 1.7 4.7 4m2.3-9.4a2 2 0 0 1 0 3.8m2.8 5.2c0-1.6-1.2-2.9-2.8-3.2" />,
  },
  {
    id: "peran",
    label: "Kelola Roles",
    hint: "Peran dan izin tabel",
    iconClass: "text-amber-600",
    icon: <Icon path="M10 2.8 15.5 4.8v4.4c0 3.5-2.3 6.1-5.5 7.3-3.2-1.2-5.5-3.8-5.5-7.3V4.8L10 2.8Zm-2 6.9 1.4 1.4 2.8-2.8" />,
  },
  {
    id: "basis-data",
    label: "Kelola Database",
    hint: "Koneksi sumber data",
    iconClass: "text-emerald-600",
    icon: <Icon path="M4 5.5c0-1 2.7-1.8 6-1.8s6 .8 6 1.8-2.7 1.8-6 1.8-6-.8-6-1.8Zm0 0v9c0 1 2.7 1.8 6 1.8s6-.8 6-1.8v-9M4 10c0 1 2.7 1.8 6 1.8s6-.8 6-1.8" />,
  },
  {
    id: "model",
    label: "Kelola AI",
    hint: "Penyedia, model, kunci",
    iconClass: "text-violet-600",
    icon: <Icon path="M10 3.2 11.7 7l3.8 1.7-3.8 1.7L10 14.2 8.3 10.4 4.5 8.7 8.3 7 10 3.2Z" />,
  },
];

function StatCard({
  label,
  value,
  hint,
  iconClass,
  iconBg,
  icon,
}: {
  label: string;
  value: number | undefined;
  hint: string;
  iconClass: string;
  iconBg: string;
  icon: React.ReactNode;
}) {
  return (
    <div className="sheet flex items-center gap-4 p-5 transition-[box-shadow,transform] duration-150 hover:-translate-y-0.5 hover:shadow-[0_6px_18px_rgba(37,99,235,0.1)]">
      <span
        className={`flex h-12 w-12 shrink-0 items-center justify-center rounded-2xl ${iconBg} ${iconClass}`}
      >
        {icon}
      </span>
      <div className="min-w-0">
        <p className="text-[0.6875rem] font-semibold tracking-wide text-muted uppercase">{label}</p>
        <p className="mt-1 text-[1.75rem] leading-none font-bold tracking-tight text-ink">
          {value === undefined ? "…" : value.toLocaleString("id-ID")}
        </p>
        <p className="mt-1.5 truncate text-[0.75rem] text-faint">{hint}</p>
      </div>
    </div>
  );
}

function DashboardTab({ onNavigate }: { onNavigate: (tab: Tab) => void }) {
  const { user } = useAuth();
  const firstName = user?.name?.split(/\s+/)[0] ?? "Admin";
  const stats = useQuery({
    queryKey: ["admin", "stats"],
    queryFn: () => api<AdminStats>("/admin/stats"),
  });

  return (
    <div className="grid gap-5">
      {stats.isError && (
        <p className="rounded-xl bg-danger-soft px-3.5 py-2.5 text-[0.875rem] text-danger">
          {(stats.error as Error).message}
        </p>
      )}

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
        <StatCard
          label="Total Users"
          value={stats.data?.users}
          hint="Akun yang bisa masuk"
          iconBg="bg-blue-100"
          iconClass="text-blue-600"
          icon={<Icon path="M7.5 9.2a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4Zm-4.7 6.3c0-2.3 2-4 4.7-4s4.7 1.7 4.7 4m2.3-9.4a2 2 0 0 1 0 3.8m2.8 5.2c0-1.6-1.2-2.9-2.8-3.2" className="h-5 w-5" />}
        />
        <StatCard
          label="Percakapan"
          value={stats.data?.sessions}
          hint="Sesi obrolan tersimpan"
          iconBg="bg-violet-100"
          iconClass="text-violet-600"
          icon={<Icon path="M4 5.2c0-.7.5-1.2 1.2-1.2h9.6c.7 0 1.2.5 1.2 1.2v7.2c0 .7-.5 1.2-1.2 1.2H8.2L4.8 16v-2.4h-.1c-.4 0-.7-.6-.7-1.2V5.2Z" className="h-5 w-5" />}
        />
        <StatCard
          label="Pesan Tersimpan"
          value={stats.data?.messages}
          hint="Tanya jawab tercatat"
          iconBg="bg-amber-100"
          iconClass="text-amber-600"
          icon={<Icon path="M4 5h12M4 10h9M4 15h10" className="h-5 w-5" />}
        />
        <StatCard
          label="Total Databases"
          value={stats.data?.databases}
          hint="Koneksi sumber data"
          iconBg="bg-emerald-100"
          iconClass="text-emerald-600"
          icon={<Icon path="M4 5.5c0-1 2.7-1.8 6-1.8s6 .8 6 1.8-2.7 1.8-6 1.8-6-.8-6-1.8Zm0 0v9c0 1 2.7 1.8 6 1.8s6-.8 6-1.8v-9M4 10c0 1 2.7 1.8 6 1.8s6-.8 6-1.8" className="h-5 w-5" />}
        />
        <StatCard
          label="Model AI"
          value={stats.data?.ai_models}
          hint="Model yang aktif"
          iconBg="bg-rose-100"
          iconClass="text-rose-600"
          icon={<Icon path="M10 3.2 11.7 7l3.8 1.7-3.8 1.7L10 14.2 8.3 10.4 4.5 8.7 8.3 7 10 3.2Z" className="h-5 w-5" />}
        />
      </div>

      <section className="sheet p-6">
        <div className="flex items-center gap-3.5">
          <BrandMark className="h-11 w-11" />
          <div className="min-w-0">
            <h2 className="text-[1.0625rem] font-bold tracking-tight text-ink">
              Selamat datang, {firstName}!
            </h2>
            <p className="mt-0.5 text-[0.8125rem] text-muted">
              Kelola darkotech AI melalui panel administrasi.
            </p>
          </div>
        </div>

        <div className="mt-5 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          {QUICK_LINKS.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => onNavigate(item.id)}
              className="flex items-center gap-3 rounded-xl border border-accent/15 bg-accent-soft/60 px-3.5 py-3 text-left transition-colors hover:border-accent/40 hover:bg-accent-soft"
            >
              <span className={`shrink-0 ${item.iconClass}`}>{item.icon}</span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-[0.8125rem] font-semibold text-ink">
                  {item.label}
                </span>
                <span className="block truncate text-[0.6875rem] text-muted">{item.hint}</span>
              </span>
            </button>
          ))}
        </div>
      </section>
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
      <button
        key={item.id}
        type="button"
        onClick={() => select(item.id)}
        aria-current={isActive ? "page" : undefined}
        className={`flex w-full items-center gap-2.5 rounded-xl px-3 py-2.5 text-left text-[0.875rem] font-medium transition-colors ${
          isActive
            ? "bg-accent text-white shadow-sm"
            : "text-ink-soft hover:bg-canvas-deep hover:text-ink"
        }`}
      >
        <span className={`shrink-0 ${isActive ? "text-white" : item.iconClass}`}>{item.icon}</span>
        <span className="min-w-0 flex-1 truncate">{item.label}</span>
      </button>
    );
  }

  return (
    <div className="admin-bg flex min-h-0 flex-1">
      {navOpen && (
        <div
          className="fixed inset-0 z-30 bg-slate-900/40 lg:hidden"
          onClick={() => setNavOpen(false)}
          aria-hidden="true"
        />
      )}

      <aside
        className={`fixed inset-y-0 left-0 z-40 flex w-64 shrink-0 flex-col border-r border-line bg-surface transition-transform duration-200 lg:static lg:translate-x-0 ${
          navOpen ? "translate-x-0" : "-translate-x-full"
        }`}
      >
        <div className="flex items-center gap-2.5 px-4 pt-5 pb-4">
          <BrandMark className="h-10 w-10 shrink-0" />
          <span className="min-w-0">
            <span className="block truncate text-[1rem] leading-tight font-bold tracking-tight text-ink">
              darkotech AI
            </span>
            <span className="block text-[0.6875rem] font-medium text-muted">Admin Panel</span>
          </span>
        </div>

        <nav className="scroll-thin flex-1 overflow-y-auto px-3 pb-3" aria-label="Menu admin">
          <p className="px-3 pt-2 pb-1.5 text-[0.6875rem] font-semibold tracking-wider text-faint uppercase">
            Menu Utama
          </p>
          <div className="grid gap-1">{MENU_UTAMA.map(renderNavItem)}</div>

          <div className="my-3 border-t border-line" />
          <p className="px-3 pb-1.5 text-[0.6875rem] font-semibold tracking-wider text-faint uppercase">
            Lainnya
          </p>
          <div className="grid gap-1">
            {MENU_LAINNYA.map(renderNavItem)}
            <button
              type="button"
              onClick={onBack}
              className="flex w-full items-center gap-2.5 rounded-xl px-3 py-2.5 text-left text-[0.875rem] font-medium text-ink-soft transition-colors hover:bg-canvas-deep hover:text-ink"
            >
              <span className="shrink-0 text-slate-500">
                <Icon path="M4 5.2c0-.7.5-1.2 1.2-1.2h9.6c.7 0 1.2.5 1.2 1.2v7.2c0 .7-.5 1.2-1.2 1.2H8.2L4.8 16v-2.4h-.1c-.4 0-.7-.6-.7-1.2V5.2Z" />
              </span>
              <span className="min-w-0 flex-1 truncate">Kembali ke Chatbot</span>
            </button>
          </div>
        </nav>

        <div className="border-t border-line p-3">
          <div className="flex items-center gap-2.5 rounded-xl bg-canvas/70 px-2.5 py-2">
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-accent text-[0.75rem] font-bold text-white">
              {(user?.name ?? "A").slice(0, 1).toUpperCase()}
            </span>
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[0.8125rem] font-semibold text-ink">
                {user?.name ?? "Admin"}
              </span>
              <span className="block truncate text-[0.6875rem] text-muted">
                {user?.role ?? (user?.is_super_admin ? "Admin utama" : "Admin")}
              </span>
            </span>
            <button
              type="button"
              onClick={signOut}
              title="Logout"
              aria-label="Logout"
              className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-faint transition-colors hover:bg-danger-soft hover:text-danger"
            >
              <Icon path="M7.5 3.5H5A1.5 1.5 0 0 0 3.5 5v10A1.5 1.5 0 0 0 5 16.5h2.5M13 6.5l3.5 3.5-3.5 3.5M16.5 10H8" />
            </button>
          </div>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center gap-3 border-b border-line/60 px-4 pt-5 pb-4 sm:px-7">
          <button
            type="button"
            onClick={() => setNavOpen(true)}
            className="btn-quiet px-2 py-1.5 lg:hidden"
            aria-label="Buka menu admin"
            title="Buka menu admin"
          >
            <Icon path="M3 5h14M3 10h14M3 15h14" className="h-5 w-5" />
          </button>
          <div className="min-w-0">
            <h1 className="truncate text-[1.35rem] leading-tight font-bold tracking-tight text-ink">
              {active.title}
            </h1>
            <p className="mt-0.5 truncate text-[0.78rem] text-muted">
              darkotech AI Management System
            </p>
          </div>
          <div className="ml-auto hidden shrink-0 items-center gap-2 rounded-xl border border-line bg-surface px-3 py-1.5 sm:flex">
            <span className="flex h-7 w-7 items-center justify-center rounded-full bg-accent text-[0.6875rem] font-bold text-white">
              {(user?.name ?? "A").slice(0, 1).toUpperCase()}
            </span>
            <span className="max-w-[10rem] truncate text-[0.78rem] font-medium text-ink">
              {user?.name ?? "Admin"}
            </span>
            <span className="chip chip-accent">
              {user?.is_super_admin ? "Admin utama" : "Admin"}
            </span>
          </div>
        </header>

        <div className="scroll-thin flex-1 overflow-y-auto px-4 pb-8 sm:px-7">
          <div className="mx-auto grid max-w-6xl gap-4">
            {tab === "ringkasan" && <DashboardTab onNavigate={select} />}
            {tab === "basis-data" && <DatabasePanel />}
            {tab === "model" && <AiPanel />}
            {tab === "peran" && <RolePanel />}
            {tab === "pengguna" && <UserPanel />}
            {tab === "panduan" && <GuidePanel />}
          </div>
        </div>
      </div>
    </div>
  );
}
