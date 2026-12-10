import { Tab } from '@heroui/react'
import { useState } from 'react'

import GlidingToggle from '@/components/GlidingToggle'
import Icon from '@/components/Icon'
import Tabs from '@/components/Tabs'

export default function TabsSection({ theme }: { theme: 'light' | 'dark' }) {
  const [outputTab, setOutputTab] = useState('video')
  const [batchTab, setBatchTab] = useState('all')
  const [mode, setMode] = useState<'quality' | 'targetSize'>('quality')
  const [themePref, setThemePref] = useState<'system' | 'light' | 'dark'>(
    'system',
  )

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center justify-between">
        <h1 className="text-lg font-semibold">
          CompressO Tabs &amp; GlidingToggle — Reference ({theme})
        </h1>
        <span className="text-xs text-zinc-500 dark:text-zinc-400">
          Tauri / HeroUI Tabs + GlidingToggle
        </span>
      </div>

      {/* Row 1: Output Settings Full-Width Tabs */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          1. Output Settings Tabs (fullWidth, h-6, 11px)
        </div>
        <div className="w-[320px]">
          <Tabs
            aria-label="Output settings"
            size="sm"
            fullWidth
            selectedKey={outputTab}
            onSelectionChange={(k) => setOutputTab(String(k))}
            classNames={{
              tab: 'h-6',
              tabContent: 'text-[11px]',
            }}
          >
            <Tab key="video" title="Video" />
            <Tab key="audio" title="Audio" />
            <Tab key="others" title="Others" />
          </Tabs>
        </div>
      </section>

      {/* Row 2: Batch Filter Tabs */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          2. Batch Filter Tabs (compact h-5, 11px)
        </div>
        <div className="w-fit">
          <Tabs
            aria-label="Batch filter"
            size="sm"
            selectedKey={batchTab}
            onSelectionChange={(k) => setBatchTab(String(k))}
            classNames={{
              tab: 'h-5',
              tabContent: 'text-[11px]',
            }}
          >
            <Tab key="all" title="All" />
            <Tab key="videos" title="Videos" />
            <Tab key="images" title="Images" />
            <Tab key="audio" title="Audio" />
          </Tabs>
        </div>
      </section>

      {/* Row 3: GlidingToggle (Quality vs Target Size) */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          3. GlidingToggle — Text Pill (Interactive &amp; Disabled)
        </div>
        <div className="flex items-center gap-6 flex-wrap">
          <GlidingToggle
            aria-label="Compression mode"
            options={[
              { value: 'quality', label: 'Quality' },
              { value: 'targetSize', label: 'Target Size' },
            ]}
            value={mode}
            onChange={(v) => setMode(v)}
          />
          <GlidingToggle
            aria-label="Disabled mode"
            options={[
              { value: 'quality', label: 'Quality' },
              { value: 'targetSize', label: 'Target Size' },
            ]}
            value="targetSize"
            onChange={() => {}}
            isDisabled
          />
        </div>
      </section>

      {/* Row 4: GlidingToggle — Icon Mode (ThemeSwitcher) */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          4. GlidingToggle — Icon Pill (ThemeSwitcher: System / Light / Dark)
        </div>
        <div className="flex items-center gap-6">
          <GlidingToggle
            aria-label="Theme preference"
            options={[
              {
                value: 'system',
                label: <Icon name="themeSystem" size={16} />,
                'aria-label': 'System',
              },
              {
                value: 'light',
                label: <Icon name="themeLight" size={16} />,
                'aria-label': 'Light',
              },
              {
                value: 'dark',
                label: <Icon name="themeDark" size={16} />,
                'aria-label': 'Dark',
              },
            ]}
            value={themePref}
            onChange={(v) => setThemePref(v)}
          />
        </div>
      </section>
    </div>
  )
}
