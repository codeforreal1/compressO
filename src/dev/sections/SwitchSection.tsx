import { useState } from 'react'

import Switch from '@/components/Switch'

export default function SwitchSection({ theme }: { theme: 'light' | 'dark' }) {
  const [lossless, setLossless] = useState(false)
  const [codec, setCodec] = useState(true)
  const [hdr, setHdr] = useState(false)
  const [autoCompress, setAutoCompress] = useState(true)
  const [watchClip, setWatchClip] = useState(false)

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center justify-between">
        <h1 className="text-lg font-semibold">
          CompressO Switch — Reference ({theme})
        </h1>
        <span className="text-xs text-zinc-500 dark:text-zinc-400">
          Tauri / HeroUI + Switch glass
        </span>
      </div>

      {/* Row 1: Standard sm (44x24) standalone */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          1. Size sm (44×24px default) — Off, On, Disabled
        </div>
        <div className="flex items-center gap-6 flex-wrap">
          <Switch size="sm" isSelected={false} />
          <Switch size="sm" isSelected={true} />
          <Switch size="sm" isSelected={false} isDisabled />
          <Switch size="sm" isSelected={true} isDisabled />
        </div>
      </section>

      {/* Row 2: Compact xs (36x18) standalone + with labels */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          2. Size xs (36×18px compact) — Off, On, With Labels, Disabled
        </div>
        <div className="flex items-center gap-6 flex-wrap">
          <Switch size="xs" isSelected={false} />
          <Switch size="xs" isSelected={true} />
          <Switch
            size="xs"
            isSelected={autoCompress}
            onValueChange={setAutoCompress}
          >
            Auto-compress
          </Switch>
          <Switch size="xs" isSelected={watchClip} onValueChange={setWatchClip}>
            Watch clipboard
          </Switch>
          <Switch size="xs" isSelected={true} isDisabled>
            Disabled
          </Switch>
        </div>
      </section>

      {/* Row 3: Output Settings style labeled rows */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          3. Output Settings Rows (interactive)
        </div>
        <div className="w-[320px] flex flex-col gap-3">
          <Switch size="sm" isSelected={lossless} onValueChange={setLossless}>
            Lossless Compression
          </Switch>
          <Switch size="sm" isSelected={codec} onValueChange={setCodec}>
            Codec
          </Switch>
          <Switch size="sm" isSelected={hdr} onValueChange={setHdr}>
            HDR Boost
          </Switch>
          <Switch size="sm" isSelected={false} isDisabled>
            Unavailable Option
          </Switch>
        </div>
      </section>

      {/* Row 4: App Settings right-aligned toggle rows */}
      <section className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-900/60 p-4 flex flex-col gap-3">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          4. Settings Row Layout (right-aligned switch)
        </div>
        <div className="w-[520px] flex flex-col divide-y divide-zinc-200 dark:divide-zinc-800">
          <div className="py-3 flex items-center justify-between gap-4">
            <div>
              <div className="text-sm">Use hardware acceleration</div>
              <div className="text-xs text-zinc-500 dark:text-zinc-400">
                Compress videos faster with hardware acceleration.
              </div>
            </div>
            <Switch size="sm" isSelected={true} />
          </div>
          <div className="py-3 flex items-center justify-between gap-4">
            <div>
              <div className="text-sm">Replace original files</div>
              <div className="text-xs text-zinc-500 dark:text-zinc-400">
                Move the original file to Trash when saving in the same folder.
              </div>
            </div>
            <Switch size="sm" isSelected={false} />
          </div>
        </div>
      </section>
    </div>
  )
}
