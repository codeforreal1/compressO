import { useState } from 'react'

import AnimatedLabel from '@/components/AnimatedLabel'
import AnimatedNumber from '@/components/AnimatedNumber'
import Button from '@/components/Button'
import DashedBorder from '@/components/DashedBorder'
import GlidingToggle from '@/components/GlidingToggle'
import Icon from '@/components/Icon'
import ScrollShadow from '@/components/ScrollShadow'

export default function UtilitiesSection() {
  const [themePref, setThemePref] = useState<'system' | 'light' | 'dark'>(
    'dark',
  )
  const [accentRgb, setAccentRgb] = useState('255 132 0')
  const [savedMb, setSavedMb] = useState(142.8)
  const [confirmClear, setConfirmClear] = useState(false)

  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-xl font-semibold">Settings & Display Utilities</h2>
        <p className="text-xs text-zinc-500 dark:text-zinc-400">
          DashedBorder, ThemeSwitcher, ColorPicker, SettingLink, ScrollShadow,
          AnimatedNumber, and AnimatedLabel
        </p>
      </div>

      {/* 1. DashedBorder (Idle & Active Dropzone states) */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          DashedBorder (Dropzone Idle & Active)
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 grid grid-cols-2 gap-4">
          <div className="relative h-24 rounded-2xl flex flex-col items-center justify-center gap-1.5 text-zinc-500 dark:text-zinc-400">
            <DashedBorder radius={16} isInteractive />
            <Icon name="dragAndDrop" size={24} />
            <span className="text-xs">Drop video, image, or audio files</span>
          </div>
          <div className="relative h-24 rounded-2xl flex flex-col items-center justify-center gap-1.5 text-primary bg-primary/[0.04]">
            <DashedBorder radius={16} isActive />
            <Icon name="dragAndDrop" size={24} />
            <span className="text-xs font-medium">Release to add 4 files</span>
          </div>
        </div>
      </section>

      {/* 2. ThemeSwitcher, ColorPicker & SettingLink */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          ThemeSwitcher, ColorPicker & SettingLink
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 flex flex-wrap items-center gap-6">
          <div className="flex items-center gap-2.5">
            <span className="text-xs text-zinc-500 dark:text-zinc-400">
              Theme
            </span>
            <GlidingToggle
              aria-label="Theme"
              value={themePref}
              onChange={setThemePref}
              options={[
                {
                  value: 'system',
                  label: <Icon name="themeSystem" size={16} />,
                },
                { value: 'light', label: <Icon name="themeLight" size={16} /> },
                { value: 'dark', label: <Icon name="themeDark" size={16} /> },
              ]}
            />
          </div>

          <div className="flex items-center gap-2.5">
            <span className="text-xs text-zinc-500 dark:text-zinc-400">
              Accent
            </span>
            <button
              type="button"
              onClick={() =>
                setAccentRgb((c) =>
                  c === '255 132 0' ? '127 70 226' : '255 132 0',
                )
              }
              className="w-8 h-8 rounded-xl border-2 border-zinc-200 dark:border-zinc-700 shadow-sm cursor-pointer"
              style={{ backgroundColor: `rgb(${accentRgb})` }}
            />
          </div>

          <div className="flex items-center gap-3 text-xs">
            <span className="text-zinc-600 dark:text-zinc-400">
              Auto-save is off.{' '}
              <button
                type="button"
                className="text-primary hover:underline font-medium"
              >
                Open Output Settings
              </button>
            </span>
          </div>
        </div>
      </section>

      {/* 3. AnimatedNumber, AnimatedLabel & ScrollShadow */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          AnimatedNumber, AnimatedLabel & ScrollShadow
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 grid grid-cols-2 gap-4 items-center">
          <div className="flex flex-col gap-3">
            <div className="flex items-center gap-3">
              <AnimatedNumber
                value={savedMb}
                format={(v) => `${v.toFixed(1)} MB`}
                className="text-2xl font-bold text-primary"
              />
              <Button
                size="sm"
                variant="flat"
                onPress={() => setSavedMb((v) => (v > 200 ? 64.2 : v + 48.5))}
              >
                Animate Value
              </Button>
            </div>
            <div className="flex items-center gap-2">
              <Button
                size="sm"
                variant="flat"
                color={confirmClear ? 'danger' : 'default'}
                onPress={() => setConfirmClear((v) => !v)}
              >
                <AnimatedLabel>
                  {confirmClear ? 'Confirm Clear Cache' : 'Clear Cache'}
                </AnimatedLabel>
              </Button>
            </div>
          </div>

          <ScrollShadow className="h-24 rounded-lg border border-zinc-200 dark:border-zinc-800 p-2.5 text-xs flex flex-col gap-1.5">
            {[
              'vacation_4k_hdr.mov — 81% saved',
              'product_demo.mp4 — 74% saved',
              'hero_banner.png — 62% saved',
              'podcast_ep12.wav — 88% saved',
              'screen_capture.mp4 — 69% saved',
              'thumbnail_raw.jpg — 54% saved',
            ].map((line) => (
              <div key={line} className="text-zinc-600 dark:text-zinc-400">
                {line}
              </div>
            ))}
          </ScrollShadow>
        </div>
      </section>
    </div>
  )
}
