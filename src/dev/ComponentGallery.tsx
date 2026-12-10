import { HeroUIProvider } from '@heroui/react'
import { useEffect, useState } from 'react'

import Button from '@/components/Button'
import { cn } from '@/utils/tailwind'
import ButtonSection from './sections/ButtonSection'
import CompositesSection from './sections/CompositesSection'
import FeedbackSection from './sections/FeedbackSection'
import InputSection from './sections/InputSection'
import OverlaysSection from './sections/OverlaysSection'
import SelectSection from './sections/SelectSection'
import SliderSection from './sections/SliderSection'
import SwitchSection from './sections/SwitchSection'
import TabsSection from './sections/TabsSection'
import UtilitiesSection from './sections/UtilitiesSection'

type GalleryComponentId =
  | 'button'
  | 'switch'
  | 'slider'
  | 'tabs'
  | 'input'
  | 'select'
  | 'feedback'
  | 'overlays'
  | 'composites'
  | 'utilities'

const ITEMS: { id: GalleryComponentId; label: string }[] = [
  { id: 'button', label: 'Button' },
  { id: 'switch', label: 'Switch' },
  { id: 'slider', label: 'Slider' },
  { id: 'tabs', label: 'Tabs & Toggle' },
  { id: 'input', label: 'Inputs' },
  { id: 'select', label: 'Select' },
  { id: 'feedback', label: 'Feedback & Display' },
  { id: 'overlays', label: 'Overlays & Dialogs' },
  { id: 'composites', label: 'Settings Composites' },
  { id: 'utilities', label: 'Utilities' },
]

export default function ComponentGallery() {
  const params = new URLSearchParams(window.location.search)
  const initialComp =
    (params.get('component') as GalleryComponentId) ||
    (params.get('gallery') as GalleryComponentId) ||
    'button'
  const initialTheme = params.get('theme') === 'light' ? 'light' : 'dark'
  const initialAccent = params.get('accent') || '255 132 0'

  const [active, setActive] = useState<GalleryComponentId>(
    ITEMS.some((i) => i.id === initialComp) ? initialComp : 'button',
  )
  const [theme, setTheme] = useState<'light' | 'dark'>(initialTheme)
  const [accent, setAccent] = useState<string>(initialAccent.replace(/,/g, ' '))

  useEffect(() => {
    const root = document.documentElement
    root.classList.toggle('dark', theme === 'dark')
    root.classList.toggle('light', theme === 'light')
    root.style.setProperty('--color-primary', accent)
  }, [theme, accent])

  return (
    <HeroUIProvider>
      <div
        className="w-[1080px] min-h-[700px] bg-white1 dark:bg-black1 text-foreground flex"
        style={{ fontFamily: 'var(--font-poppins)' }}
      >
        {/* Left Sidebar */}
        <aside className="w-[210px] shrink-0 border-r border-zinc-200 dark:border-zinc-800 p-3 flex flex-col justify-between">
          <div className="flex flex-col gap-1">
            <div className="px-2.5 py-2 text-xs font-semibold tracking-wide text-zinc-500 dark:text-zinc-400">
              COMPONENTS
            </div>
            {ITEMS.map((item) => {
              const isSelected = item.id === active
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setActive(item.id)}
                  className={cn(
                    'w-full text-left px-3 py-2 rounded-lg text-sm transition-colors',
                    isSelected
                      ? 'bg-zinc-100 dark:bg-zinc-900 border border-zinc-200 dark:border-white/10 text-foreground font-medium'
                      : 'border border-transparent text-zinc-600 dark:text-zinc-400 hover:bg-zinc-100/60 dark:hover:bg-white/[0.04]',
                  )}
                >
                  {item.label}
                </button>
              )
            })}
          </div>

          <div className="flex items-center gap-2 pt-3 border-t border-zinc-200 dark:border-zinc-800">
            <Button
              size="sm"
              variant="flat"
              className="flex-1"
              onPress={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
            >
              {theme === 'dark' ? 'Light' : 'Dark'}
            </Button>
            <Button
              size="sm"
              variant="flat"
              className="flex-1"
              onPress={() =>
                setAccent((a) =>
                  a === '255 132 0' ? '127 70 226' : '255 132 0',
                )
              }
            >
              Accent
            </Button>
          </div>
        </aside>

        {/* Main Preview Canvas */}
        <main className="flex-1 p-6">
          {active === 'button' ? (
            <ButtonSection theme={theme} />
          ) : active === 'switch' ? (
            <SwitchSection theme={theme} />
          ) : active === 'slider' ? (
            <SliderSection theme={theme} />
          ) : active === 'tabs' ? (
            <TabsSection theme={theme} />
          ) : active === 'input' ? (
            <InputSection theme={theme} />
          ) : active === 'select' ? (
            <SelectSection theme={theme} />
          ) : active === 'feedback' ? (
            <FeedbackSection />
          ) : active === 'overlays' ? (
            <OverlaysSection />
          ) : active === 'composites' ? (
            <CompositesSection />
          ) : (
            <UtilitiesSection />
          )}
        </main>
      </div>
    </HeroUIProvider>
  )
}
