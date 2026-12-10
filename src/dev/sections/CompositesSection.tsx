import { useState } from 'react'

import Button from '@/components/Button'
import Checkbox from '@/components/Checkbox'
import Code from '@/components/Code'
import Slider from '@/components/Slider'
import StepperInput from '@/components/StepperInput'
import TextArea from '@/components/TextArea'
import ToggleSection from '@/components/ToggleSection'
import UnitSwitch from '@/components/UnitSwitch'

export default function CompositesSection() {
  const [stripMeta, setStripMeta] = useState(true)
  const [keepChapters, setKeepChapters] = useState(true)
  const [fastStart, setFastStart] = useState(false)
  const [targetSize, setTargetSize] = useState(25)
  const [isGb, setIsGb] = useState(false)
  const [mode, setMode] = useState<'quality' | 'size'>('quality')
  const [quality, setQuality] = useState(75)
  const [notes, setNotes] = useState('Converted for web upload')

  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-xl font-semibold">Output Settings Composites</h2>
        <p className="text-xs text-zinc-500 dark:text-zinc-400">
          Checkbox, TextArea, StepperInput, UnitSwitch, ToggleSection,
          SlidingPanels, ShortcutHint, and Code
        </p>
      </div>

      {/* 1. ToggleSection + SlidingPanels & StepperInput + UnitSwitch */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          ToggleSection, SlidingPanels, StepperInput & UnitSwitch
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 grid grid-cols-2 gap-4 items-start">
          <ToggleSection
            aria-label="Compression mode"
            value={mode}
            onChange={setMode}
            options={[
              {
                value: 'quality',
                label: 'Quality',
                content: (
                  <Slider
                    label="Quality"
                    value={quality}
                    onChange={(v) => setQuality(Number(v))}
                    minValue={10}
                    maxValue={100}
                    step={5}
                  />
                ),
              },
              {
                value: 'size',
                label: 'Target Size',
                content: (
                  <StepperInput
                    aria-label="Target file size"
                    label="Target File Size"
                    value={targetSize}
                    onChange={setTargetSize}
                    minValue={1}
                    maxValue={500}
                    step={1}
                    decreaseLabel="Decrease"
                    increaseLabel="Increase"
                    unit={
                      <UnitSwitch
                        units={['MB', 'GB']}
                        isLarger={isGb}
                        onToggle={() => setIsGb((v) => !v)}
                      />
                    }
                  />
                ),
              },
            ]}
          />

          <div className="flex flex-col gap-3">
            <StepperInput
              aria-label="Target size"
              label="Target Size (with UnitSwitch)"
              value={targetSize}
              onChange={setTargetSize}
              minValue={1}
              maxValue={500}
              step={1}
              decreaseLabel="Decrease"
              increaseLabel="Increase"
              unit={
                <UnitSwitch
                  units={['MB', 'GB']}
                  isLarger={isGb}
                  onToggle={() => setIsGb((v) => !v)}
                />
              }
            />
          </div>
        </div>
      </section>

      {/* 2. Checkbox & TextArea */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          Checkbox & TextArea
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 grid grid-cols-2 gap-4 items-start">
          <div className="flex flex-col gap-2.5 pt-1">
            <Checkbox isSelected={stripMeta} onValueChange={setStripMeta}>
              <span className="text-xs">Strip GPS & device metadata</span>
            </Checkbox>
            <Checkbox isSelected={keepChapters} onValueChange={setKeepChapters}>
              <span className="text-xs">Preserve chapter markers</span>
            </Checkbox>
            <Checkbox isSelected={fastStart} onValueChange={setFastStart}>
              <span className="text-xs">Enable web fast-start (moov atom)</span>
            </Checkbox>
            <Checkbox isSelected isDisabled>
              <span className="text-xs">Skip attached cover art (V:0)</span>
            </Checkbox>
          </div>

          <TextArea
            label="Custom Comment Metadata"
            placeholder="Optional comment tag..."
            value={notes}
            onValueChange={setNotes}
            minRows={3}
          />
        </div>
      </section>

      {/* 3. ShortcutHint & Code */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          ShortcutHint & Inline Code
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 flex flex-wrap items-center gap-4">
          <Button size="sm" variant="solid" color="primary">
            <span>Compress</span>
            <kbd className="ml-1 inline-flex items-center rounded-md px-1.5 py-0.5 text-[11px] font-medium bg-black/15 dark:bg-white/15">
              ⌘ ⇧ ↵
            </kbd>
          </Button>
          <Button size="sm" variant="flat">
            <span>Settings</span>
            <kbd className="ml-1 inline-flex items-center rounded-md px-1.5 py-0.5 text-[11px] font-medium bg-black/10 dark:bg-white/15">
              ⌘ ,
            </kbd>
          </Button>

          <Code size="sm">-select_streams V:0</Code>
          <Code size="sm" color="primary">
            hevc_videotoolbox
          </Code>
          <Code size="sm" color="success">
            -crf 24
          </Code>
          <Code size="sm" color="danger">
            exit 1
          </Code>
        </div>
      </section>
    </div>
  )
}
