import { useMemo, useState } from "react";
import guideData from "./guideData.json";

interface GuideStep {
  no: number;
  text: string;
  desc: string;
  img?: string;
  label?: string;
}

interface GuideSection {
  id: string;
  title: string;
  steps: GuideStep[];
}

interface GuideMenu {
  id: string;
  title: string;
  icon?: string;
  color?: string;
  desc?: string;
  sections: GuideSection[];
}

const menus = guideData as GuideMenu[];

export function GuidePanel() {
  const [activeMenu, setActiveMenu] = useState(menus[0]?.id ?? "");
  const [query, setQuery] = useState("");

  const menu = menus.find((item) => item.id === activeMenu) ?? menus[0];

  const sections = useMemo(() => {
    if (!menu) return [];
    const needle = query.trim().toLowerCase();
    if (!needle) return menu.sections;
    return menu.sections
      .map((section) => ({
        ...section,
        steps: section.steps.filter(
          (step) =>
            step.text.toLowerCase().includes(needle) ||
            step.label?.toLowerCase().includes(needle) ||
            section.title.toLowerCase().includes(needle),
        ),
      }))
      .filter((section) => section.steps.length > 0 || section.title.toLowerCase().includes(needle));
  }, [menu, query]);

  if (!menu) {
    return (
      <section className="sheet p-5">
        <p className="text-[0.875rem] text-muted">Panduan belum tersedia.</p>
      </section>
    );
  }

  return (
    <div className="grid gap-4">
      <section className="sheet p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-[0.9375rem] font-semibold text-ink">Panduan penggunaan</h2>
            <p className="mt-1 text-[0.8125rem] text-muted">
              Langkah singkat untuk setiap fitur darkotech AI.
            </p>
          </div>
          <div className="w-full sm:w-64">
            <label htmlFor="guide-search" className="sr-only">
              Cari panduan
            </label>
            <input
              id="guide-search"
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              className="field"
              placeholder="Cari langkah…"
            />
          </div>
        </div>

        <nav className="mt-4 flex flex-wrap gap-2" aria-label="Topik panduan">
          {menus.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setActiveMenu(item.id)}
              aria-pressed={item.id === menu.id}
              className={
                item.id === menu.id
                  ? "rounded-full border border-accent bg-accent-soft px-3 py-1.5 text-[0.8125rem] font-medium text-ink"
                  : "rounded-full border border-line px-3 py-1.5 text-[0.8125rem] text-muted transition-colors hover:border-accent/50 hover:text-ink"
              }
            >
              {item.title}
            </button>
          ))}
        </nav>
      </section>

      <section className="sheet p-5">
        <h3 className="text-[1.0625rem] font-semibold text-ink">{menu.title}</h3>
        {menu.desc && <p className="mt-1 text-[0.875rem] leading-relaxed text-muted">{menu.desc}</p>}

        {sections.length === 0 && (
          <p className="mt-4 text-[0.875rem] text-muted">Tidak ada langkah yang cocok dengan pencarian.</p>
        )}

        <div className="mt-5 grid gap-6">
          {sections.map((section) => (
            <div key={section.id}>
              <h4 className="text-[0.9375rem] font-semibold text-ink">{section.title}</h4>
              <ol className="mt-3 grid gap-4">
                {section.steps.map((step, index) => (
                  <li key={`${section.id}-${index}`} className="grid gap-2 sm:grid-cols-[2rem_1fr]">
                    <span className="flex h-7 w-7 items-center justify-center rounded-full bg-accent-soft text-[0.8125rem] font-semibold text-accent">
                      {step.no || index + 1}
                    </span>
                    <div className="min-w-0">
                      <p className="text-[0.875rem] font-medium leading-snug text-ink">{step.text}</p>
                      {step.label && (
                        <p className="mt-0.5 text-[0.75rem] text-faint">{step.label}</p>
                      )}
                      {step.desc && (
                        <div
                          className="guide-desc mt-2 text-[0.8125rem] leading-relaxed text-ink-soft"
                          dangerouslySetInnerHTML={{ __html: step.desc }}
                        />
                      )}
                      {step.img && (
                        <img
                          src={`/admin_guide/${step.img}`}
                          alt={step.text}
                          loading="lazy"
                          className="mt-3 w-full max-w-xl rounded-xl border border-line bg-canvas"
                        />
                      )}
                    </div>
                  </li>
                ))}
              </ol>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
