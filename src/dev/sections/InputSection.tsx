import { useState } from 'react'

import Icon from '@/components/Icon'
import NumberInput from '@/components/NumberInput'
import TextInput from '@/components/TextInput'

export default function InputSection({ theme }: { theme: 'light' | 'dark' }) {
  const [presetName, setPresetName] = useState('Web Optimized')
  const [prefix, setPrefix] = useState('')
  const [search, setSearch] = useState('hardware')
  const [width, setWidth] = useState(1920)
  const [height, setHeight] = useState(1080)

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center justify-between">
        <h1 className="text-lg font-semibold">
          CompressO TextInput &amp; NumberInput — Reference ({theme})
        </h1>
        <span className="text-xs text-zinc-500 dark:text-zinc-400">
          Tauri / HeroUI + glassTrack
        </span>
      </div>

      {/* Row 1: Standard TextInput */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          1. TextInput (outside label, value &amp; placeholder)
        </div>
        <div className="grid grid-cols-2 gap-4 max-w-[600px]">
          <TextInput
            label="Preset Name"
            placeholder="Enter preset name"
            value={presetName}
            onValueChange={setPresetName}
          />
          <TextInput
            label="File Prefix"
            placeholder="e.g. compressed_"
            value={prefix}
            onValueChange={setPrefix}
          />
        </div>
      </section>

      {/* Row 2: Search & Clearable + Unit Suffix */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          2. Start Icon, Clearable &amp; Suffix Content
        </div>
        <div className="grid grid-cols-2 gap-4 max-w-[600px]">
          <TextInput
            aria-label="Search settings"
            placeholder="Search settings"
            value={search}
            onValueChange={setSearch}
            isClearable
            startContent={
              <Icon
                name="search"
                size={16}
                className="text-zinc-500 dark:text-zinc-400"
              />
            }
          />
          <TextInput
            aria-label="Target size"
            placeholder="10"
            defaultValue="25"
            endContent={
              <span className="text-xs text-zinc-500 dark:text-zinc-400">
                MB
              </span>
            }
          />
        </div>
      </section>

      {/* Row 3: NumberInput (Dimensions) */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          3. NumberInput (Dimensions: Width × Height)
        </div>
        <div className="grid grid-cols-2 gap-4 max-w-[400px]">
          <NumberInput
            label="Width"
            labelPlacement="outside"
            value={width}
            onValueChange={setWidth}
            minValue={16}
            maxValue={7680}
            endContent={
              <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                px
              </span>
            }
          />
          <NumberInput
            label="Height"
            labelPlacement="outside"
            value={height}
            onValueChange={setHeight}
            minValue={16}
            maxValue={4320}
            endContent={
              <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                px
              </span>
            }
          />
        </div>
      </section>

      {/* Row 4: Error & Disabled */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          4. Validation Error &amp; Disabled States
        </div>
        <div className="grid grid-cols-2 gap-4 max-w-[600px]">
          <TextInput
            label="Custom Name"
            defaultValue="invalid/name"
            isInvalid
            errorMessage="Filename cannot contain slashes."
          />
          <TextInput
            label="Output Folder"
            defaultValue="~/Movies/CompressO"
            isDisabled
          />
        </div>
      </section>
    </div>
  )
}
