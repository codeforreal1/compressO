import { AccordionItem } from '@heroui/react'
import { useState } from 'react'

import Accordion from '@/components/Accordion'
import Button from '@/components/Button'
import Divider from '@/components/Divider'
import Dropdown, {
  DropdownItem,
  DropdownMenu,
  DropdownTrigger,
} from '@/components/Dropdown'
import Icon from '@/components/Icon'
import Popover, { PopoverContent, PopoverTrigger } from '@/components/Popover'
import { glassBorder } from '@/utils/glass'
import { cn } from '@/utils/tailwind'

export default function OverlaysSection() {
  const [modalOpen, setModalOpen] = useState(false)

  return (
    <div className="flex flex-col gap-5">
      <div>
        <h2 className="text-xl font-semibold">Overlays & Dialogs</h2>
        <p className="text-xs text-zinc-500 dark:text-zinc-400">
          Modal, AlertDialog, Dropdown, Popover, and Accordion
        </p>
      </div>

      {/* 1. Interactive Triggers (Dropdown, Popover, Modal) */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          Interactive Triggers (Dropdown, Popover, Modal)
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 flex flex-wrap items-center gap-3">
          <Dropdown>
            <DropdownTrigger>
              <Button
                size="sm"
                variant="flat"
                endContent={<Icon name="chevron" size={14} />}
              >
                Actions Menu
              </Button>
            </DropdownTrigger>
            <DropdownMenu aria-label="Actions">
              <DropdownItem
                key="save"
                startContent={<Icon name="download" size={15} />}
              >
                Save Copy
              </DropdownItem>
              <DropdownItem
                key="reveal"
                startContent={<Icon name="fileExplorer" size={15} />}
              >
                Reveal in Finder
              </DropdownItem>
              <DropdownItem
                key="delete"
                color="danger"
                className="text-danger"
                startContent={<Icon name="trash" size={15} />}
              >
                Remove from Queue
              </DropdownItem>
            </DropdownMenu>
          </Dropdown>

          <Popover placement="bottom-start">
            <PopoverTrigger>
              <Button size="sm" variant="flat">
                Open Popover
              </Button>
            </PopoverTrigger>
            <PopoverContent className="p-3 w-60">
              <div className="flex flex-col gap-1">
                <div className="text-xs font-semibold">Compression Preset</div>
                <div className="text-xs text-zinc-500 dark:text-zinc-400">
                  H.265 CRF 26 · Hardware accelerated · Keep metadata
                </div>
              </div>
            </PopoverContent>
          </Popover>

          <Button
            size="sm"
            variant="solid"
            color="primary"
            onPress={() => setModalOpen((v) => !v)}
          >
            {modalOpen ? 'Close Modal' : 'Preview Modal'}
          </Button>
        </div>
      </section>

      {/* 2. AlertDialog & Popover Surface Anatomy (inline preview) */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          AlertDialog & Floating Menu Surfaces
        </div>
        <div className="p-4 rounded-xl border border-zinc-200 dark:border-zinc-800 grid grid-cols-2 gap-4 items-start">
          {/* AlertDialog card anatomy matching src/ui/Dialogs/AlertDialog.tsx */}
          <div className="w-full max-w-[320px] rounded-2xl bg-zinc-100 dark:bg-zinc-900 border border-black/[0.06] dark:border-white/10 shadow-lg overflow-hidden pb-2">
            <div className="flex flex-col justify-center items-center pt-5 pb-1 px-4">
              <Icon name="warning" size={56} className="text-yellow-500 mb-2" />
              <p className="text-lg font-semibold text-center">
                Replace original files?
              </p>
            </div>
            <p className="px-6 mt-1 text-xs text-center text-zinc-700 dark:text-zinc-400">
              Original media will be moved to the Trash after compression
              succeeds.
            </p>
            <Divider className="my-3.5" />
            <div className="px-5 py-1 flex items-center gap-2">
              <Button size="sm" variant="flat" fullWidth>
                Cancel
              </Button>
              <Button size="sm" variant="solid" color="danger" fullWidth>
                Replace
              </Button>
            </div>
          </div>

          {/* Floating Glass Menu / Popover surface anatomy */}
          <div className="flex flex-col gap-3">
            <div
              className={cn(
                'w-full rounded-xl bg-white dark:bg-zinc-900 p-1.5 shadow-lg flex flex-col gap-0.5',
                glassBorder,
              )}
            >
              <div className="px-2.5 py-1.5 rounded-md bg-black/[0.05] dark:bg-white/[0.06] flex items-center justify-between text-xs">
                <span className="flex items-center gap-2">
                  <Icon name="download" size={15} />
                  Save Copy
                </span>
                <span className="text-[11px] text-zinc-400">⌘S</span>
              </div>
              <div className="px-2.5 py-1.5 rounded-md flex items-center justify-between text-xs">
                <span className="flex items-center gap-2">
                  <Icon name="fileExplorer" size={15} />
                  Reveal in Finder
                </span>
              </div>
              <Divider className="my-1" />
              <div className="px-2.5 py-1.5 rounded-md flex items-center justify-between text-xs text-danger">
                <span className="flex items-center gap-2">
                  <Icon name="trash" size={15} />
                  Remove from Queue
                </span>
              </div>
            </div>
          </div>
        </div>
      </section>

      {/* 3. Accordion */}
      <section className="flex flex-col gap-2">
        <div className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
          Accordion
        </div>
        <div className="px-4 py-2 rounded-xl border border-zinc-200 dark:border-zinc-800">
          <Accordion defaultExpandedKeys={['encoding']} isCompact>
            <AccordionItem
              key="encoding"
              aria-label="Encoding Details"
              title={
                <span className="text-sm font-medium">Encoding Details</span>
              }
              subtitle={
                <span className="text-xs text-zinc-500 dark:text-zinc-400">
                  H.265 · Main10 · VideoToolbox
                </span>
              }
            >
              <div className="text-xs text-zinc-600 dark:text-zinc-400 pb-2">
                Uses Apple Silicon hardware encoding with automatic CPU fallback
                when target-size retries require tighter bitrate control.
              </div>
            </AccordionItem>
            <AccordionItem
              key="metadata"
              aria-label="Metadata & Chapters"
              title={
                <span className="text-sm font-medium">Metadata & Chapters</span>
              }
              subtitle={
                <span className="text-xs text-zinc-500 dark:text-zinc-400">
                  Keep creation time, strip GPS tags
                </span>
              }
            >
              <div className="text-xs text-zinc-600 dark:text-zinc-400 pb-2">
                Preserves container timestamps and chapter markers while
                stripping sensitive location metadata.
              </div>
            </AccordionItem>
          </Accordion>
        </div>
      </section>
    </div>
  )
}
