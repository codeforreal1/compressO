import { HeroUIProvider } from '@heroui/react'
import { useEffect } from 'react'

import Button from '@/components/Button'
import Icon from '@/components/Icon'

/**
 * Dev-only Component Parity Gallery for `Button`.
 * Opened via `http://localhost:3001/?gallery=button&theme=light|dark` (and optional `&accent=R,G,B`).
 * Layout & spacing match `gpui-app/src/gallery/button.rs` 1:1 for pixel-accurate Before/After diffs.
 */
export default function ButtonGallery() {
  const params = new URLSearchParams(window.location.search)
  const theme = params.get('theme') === 'light' ? 'light' : 'dark'
  const accent = params.get('accent')

  useEffect(() => {
    const root = document.documentElement
    root.classList.toggle('dark', theme === 'dark')
    root.classList.toggle('light', theme === 'light')
    if (accent) {
      root.style.setProperty('--color-primary', accent.replace(/,/g, ' '))
    } else {
      root.style.setProperty('--color-primary', '255 132 0')
    }
  }, [theme, accent])

  return (
    <HeroUIProvider>
      <div
        className="w-[880px] min-h-[680px] p-6 bg-white1 dark:bg-black1 text-foreground flex flex-col gap-5"
        style={{ fontFamily: 'var(--font-poppins)' }}
      >
        <div className="flex items-center justify-between">
          <h1 className="text-lg font-semibold">
            CompressO Button — Reference ({theme})
          </h1>
          <span className="text-xs text-zinc-500 dark:text-zinc-400">
            Tauri / HeroUI + glass.ts
          </span>
        </div>

        {/* Row 1: Flat (default glass + semantic flat) */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
          <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
            1. Flat (default = glassSurface; colored = translucent 20%)
          </div>
          <div className="flex items-center gap-3 flex-wrap">
            <Button size="sm" variant="flat" color="default">
              Add more
            </Button>
            <Button size="md" variant="flat" color="default">
              View Full Info
            </Button>
            <Button size="sm" variant="flat" color="primary">
              Primary
            </Button>
            <Button size="sm" variant="flat" color="danger">
              Delete
            </Button>
            <Button size="sm" variant="flat" color="success">
              Saved
            </Button>
          </div>
        </section>

        {/* Row 2: Solid (glassTint on colored) + Full-Width Process CTA */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
          <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
            2. Solid (colored = glassTint) &amp; Primary CTA
          </div>
          <div className="flex items-center gap-3 flex-wrap">
            <Button size="sm" variant="solid" color="default">
              Default
            </Button>
            <Button size="sm" variant="solid" color="primary">
              Apply
            </Button>
            <Button size="md" variant="solid" color="primary">
              Process
            </Button>
            <Button size="sm" variant="solid" color="danger">
              Confirm Delete
            </Button>
            <Button size="sm" variant="solid" color="success">
              Done
            </Button>
          </div>
          <div className="w-[320px]">
            <Button fullWidth size="md" variant="solid" color="primary">
              Process
            </Button>
          </div>
        </section>

        {/* Row 3: Light & Bordered */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
          <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
            3. Light &amp; Bordered
          </div>
          <div className="flex items-center gap-3 flex-wrap">
            <Button size="sm" variant="light" color="default">
              Cancel
            </Button>
            <Button size="sm" variant="light" color="danger">
              Remove
            </Button>
            <Button size="sm" variant="bordered" color="default">
              Open App
            </Button>
            <Button size="sm" variant="bordered" color="primary">
              Outline Primary
            </Button>
            <Button size="sm" variant="bordered" color="danger">
              Outline Danger
            </Button>
          </div>
        </section>

        {/* Row 4: Icon-only, Radii (md / lg / full), Start/End Content, Custom BG */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
          <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
            4. Icons, Radii &amp; Custom BG Override
          </div>
          <div className="flex items-center gap-3 flex-wrap">
            <Button
              size="sm"
              variant="flat"
              color="default"
              startContent={<Icon name="addMedia" size={18} />}
            >
              Add more
            </Button>
            <Button size="sm" variant="flat" isIconOnly>
              <Icon name="fileExplorer" size={18} />
            </Button>
            <Button size="sm" variant="flat" isIconOnly radius="full">
              <Icon name="cross" size={18} />
            </Button>
            <Button size="sm" variant="light" isIconOnly>
              <Icon name="setting" size={20} />
            </Button>
            <Button size="sm" variant="light" isIconOnly radius="full">
              <Icon name="redo" size={18} />
            </Button>
            <Button
              size="sm"
              isIconOnly
              radius="full"
              className="bg-black/70 text-white"
            >
              <Icon name="pencil" size={16} />
            </Button>
            <Button size="md" variant="flat" radius="lg">
              Radius LG
            </Button>
          </div>
        </section>

        {/* Row 5: Interactive States (Disabled & Loading) */}
        <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
          <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
            5. States (Disabled &amp; Loading)
          </div>
          <div className="flex items-center gap-3 flex-wrap">
            <Button size="sm" variant="flat" color="default" isDisabled>
              Disabled Glass
            </Button>
            <Button size="md" variant="solid" color="primary" isDisabled>
              Disabled Primary
            </Button>
            <Button size="sm" variant="flat" color="default" isLoading>
              Loading
            </Button>
            <Button size="md" variant="solid" color="primary" isLoading>
              Processing
            </Button>
          </div>
        </section>
      </div>
    </HeroUIProvider>
  )
}
