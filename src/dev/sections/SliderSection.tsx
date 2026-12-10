import { useState } from 'react'

import Slider from '@/components/Slider'

export default function SliderSection({ theme }: { theme: 'light' | 'dark' }) {
  const [quality, setQuality] = useState(50)
  const [speed, setSpeed] = useState(1.5)
  const [rotationPos, setRotationPos] = useState(20)
  const [rotationNeg, setRotationNeg] = useState(-15)

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center justify-between">
        <h1 className="text-lg font-semibold">
          CompressO Slider — Reference ({theme})
        </h1>
        <span className="text-xs text-zinc-500 dark:text-zinc-400">
          Tauri / Custom frosted bar Slider
        </span>
      </div>

      {/* Row 1: Quality Slider (Output Settings signature) */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          1. Quality Slider (marks + primary value + double-click reset)
        </div>
        <div className="w-[340px]">
          <Slider
            label="Quality"
            value={quality}
            onChange={(v) => setQuality(Number(v))}
            minValue={0}
            maxValue={100}
            resetValue={50}
            getValue={(v) => `${v}%`}
            classNames={{ value: 'text-primary' }}
            marks={[
              { value: 0, label: 'Low' },
              { value: 50, label: 'Medium' },
              { value: 100, label: 'High' },
            ]}
          />
        </div>
      </section>

      {/* Row 2: Stepped Slider with Ticks */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          2. Stepped Slider with Ticks (Speed 0.25x–4.0x)
        </div>
        <div className="w-[340px]">
          <Slider
            label="Speed"
            value={speed}
            onChange={(v) => setSpeed(Number(v))}
            minValue={0.25}
            maxValue={4}
            step={0.25}
            resetValue={1}
            getValue={(v) => `${v}x`}
            marks={[
              { value: 0.25, label: '0.25x' },
              { value: 1, label: '1x' },
              { value: 2, label: '2x' },
              { value: 4, label: '4x' },
            ]}
          />
        </div>
      </section>

      {/* Row 3: Bipolar Origin Sliders */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          3. Bipolar Origin Sliders (origin = 0)
        </div>
        <div className="w-[340px] flex flex-col gap-3">
          <Slider
            label="Straighten"
            value={rotationPos}
            onChange={(v) => setRotationPos(Number(v))}
            minValue={-45}
            maxValue={45}
            step={5}
            origin={0}
            resetValue={0}
            getValue={(v) => `${v}°`}
          />
          <Slider
            label="Balance"
            value={rotationNeg}
            onChange={(v) => setRotationNeg(Number(v))}
            minValue={-45}
            maxValue={45}
            step={5}
            origin={0}
            resetValue={0}
            getValue={(v) => `${v}°`}
          />
        </div>
      </section>

      {/* Row 4: Edge Values & Disabled */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          4. Edge Values (0%, 100%) &amp; Disabled
        </div>
        <div className="w-[340px] flex flex-col gap-3">
          <Slider
            label="Minimum"
            value={0}
            minValue={0}
            maxValue={100}
            getValue={(v) => `${v}%`}
          />
          <Slider
            label="Maximum"
            value={100}
            minValue={0}
            maxValue={100}
            getValue={(v) => `${v}%`}
          />
          <Slider
            label="Disabled"
            value={65}
            minValue={0}
            maxValue={100}
            getValue={(v) => `${v}%`}
            isDisabled
          />
        </div>
      </section>
    </div>
  )
}
