import { SelectSection as HeroSelectSection, SelectItem } from '@heroui/react'
import { useState } from 'react'

import Select from '@/components/Select'

export default function SelectSection({ theme }: { theme: 'light' | 'dark' }) {
  const [preset, setPreset] = useState('standard')
  const [ext, setExt] = useState('mp4')
  const [codec, setCodec] = useState('h264')
  const [fps, setFps] = useState('same')

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center justify-between">
        <h1 className="text-lg font-semibold">
          CompressO Select — Reference ({theme})
        </h1>
        <span className="text-xs text-zinc-500 dark:text-zinc-400">
          Tauri / HeroUI Select + glass
        </span>
      </div>

      {/* Row 1: Preset & Extension */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          1. Output Settings Selectors (Preset &amp; Extension)
        </div>
        <div className="grid grid-cols-2 gap-4 max-w-[600px]">
          <Select
            label="Preset:"
            selectedKeys={[preset]}
            onSelectionChange={(keys) => {
              const first = [...keys][0]
              if (first) setPreset(String(first))
            }}
          >
            <SelectItem key="standard">Standard</SelectItem>
            <SelectItem key="small">Small (chat apps)</SelectItem>
            <SelectItem key="high">High quality</SelectItem>
          </Select>
          <Select
            label="Extension:"
            selectedKeys={[ext]}
            onSelectionChange={(keys) => {
              const first = [...keys][0]
              if (first) setExt(String(first))
            }}
          >
            <HeroSelectSection title="Video">
              <SelectItem key="mp4">mp4</SelectItem>
              <SelectItem key="mov">mov</SelectItem>
              <SelectItem key="mkv">mkv</SelectItem>
              <SelectItem key="webm">webm</SelectItem>
              <SelectItem key="gif">gif</SelectItem>
            </HeroSelectSection>
            <HeroSelectSection title="Audio Only">
              <SelectItem key="mp3">mp3</SelectItem>
              <SelectItem key="m4a">m4a</SelectItem>
            </HeroSelectSection>
          </Select>
        </div>
      </section>

      {/* Row 2: Codec & FPS */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          2. Codec &amp; FPS Selectors
        </div>
        <div className="grid grid-cols-2 gap-4 max-w-[600px]">
          <Select
            label="Video Codec"
            selectedKeys={[codec]}
            onSelectionChange={(keys) => {
              const first = [...keys][0]
              if (first) setCodec(String(first))
            }}
          >
            <SelectItem key="h264">H.264 (AVC)</SelectItem>
            <SelectItem key="h265">H.265 (HEVC)</SelectItem>
            <SelectItem key="av1">AV1</SelectItem>
          </Select>
          <Select
            label="FPS"
            selectedKeys={[fps]}
            onSelectionChange={(keys) => {
              const first = [...keys][0]
              if (first) setFps(String(first))
            }}
          >
            <SelectItem key="same">Same as input</SelectItem>
            <SelectItem key="60">60 fps</SelectItem>
            <SelectItem key="30">30 fps</SelectItem>
            <SelectItem key="24">24 fps</SelectItem>
          </Select>
        </div>
      </section>

      {/* Row 3: Placeholder & Disabled */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          3. Placeholder &amp; Disabled States
        </div>
        <div className="grid grid-cols-2 gap-4 max-w-[600px]">
          <Select label="Language" placeholder="Choose language">
            <SelectItem key="en">English</SelectItem>
            <SelectItem key="es">Español</SelectItem>
            <SelectItem key="ja">日本語</SelectItem>
          </Select>
          <Select label="Save Location" selectedKeys={['same']} isDisabled>
            <SelectItem key="same">Same folder as original</SelectItem>
          </Select>
        </div>
      </section>
    </div>
  )
}
