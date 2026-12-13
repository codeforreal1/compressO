import { Tab } from '@heroui/react'
import { startCase } from 'lodash'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useSnapshot } from 'valtio'

import Code from '@/components/Code'
import Divider from '@/components/Divider'
import ScrollShadow from '@/components/ScrollShadow'
import Spinner from '@/components/Spinner'
import Tabs from '@/components/Tabs'
import { getDocumentMetadata } from '@/tauri/commands/document'
import { isPdfExtension } from '@/types/compression'
import { formatBytes } from '@/utils/fs'
import { appProxy } from '../-state'

type DocumentInfoProps = {
  mediaIndex: number
}

const TABS = {
  container: { id: 'container' },
  metadata: { id: 'metadata' },
} as const

function DocumentInfo({ mediaIndex }: DocumentInfoProps) {
  const { t } = useTranslation()
  const {
    state: { media },
  } = useSnapshot(appProxy)

  const docItem =
    mediaIndex >= 0 && media[mediaIndex]?.type === 'document'
      ? media[mediaIndex]
      : null

  const [tab, setTab] = useState<keyof typeof TABS>('container')
  const [metadata, setMetadata] = useState<Record<string, string> | null>(null)
  const [loadingMetadata, setLoadingMetadata] = useState(false)

  const pathRaw = docItem?.pathRaw

  useEffect(() => {
    if (tab !== 'metadata' || !pathRaw) return
    let cancelled = false
    setLoadingMetadata(true)
    getDocumentMetadata(pathRaw)
      .then((data) => {
        if (!cancelled) setMetadata(data)
      })
      .catch(() => {
        if (!cancelled) setMetadata({})
      })
      .finally(() => {
        if (!cancelled) setLoadingMetadata(false)
      })
    return () => {
      cancelled = true
    }
  }, [tab, pathRaw])

  if (!docItem) return null

  const info = docItem.documentInfoRaw
  const pageSizeDisplay = info
    ? `${Math.round(info.widthPt)} × ${Math.round(info.heightPt)} pt`
    : null
  const metadataEntries = Object.entries(metadata ?? {})

  return (
    <section className="flex flex-col flex-1 min-h-0">
      <div className="w-full flex justify-center">
        <Tabs
          aria-label={t('mediaInfo.tabs.container')}
          size="sm"
          selectedKey={tab}
          onSelectionChange={(key) => setTab(key as keyof typeof TABS)}
          classNames={{
            tabContent: 'text-[11px]',
            tab: 'h-6',
          }}
        >
          {Object.values(TABS).map((item) => (
            <Tab
              key={item.id}
              value={item.id}
              title={t(`mediaInfo.tabs.${item.id}`)}
            />
          ))}
        </Tabs>
      </div>

      <ScrollShadow
        className="mt-6 overflow-y-auto max-h-[calc(100vh-200px)] pb-10"
        hideScrollBar
      >
        {tab === 'container' ? (
          <div className="space-y-4">
            {docItem.pathRaw ? (
              <>
                <InfoItem
                  label={t('mediaInfo.fullPath')}
                  value={
                    <Code size="sm" className="text-xs max-w-[100%] truncate">
                      {docItem.pathRaw}
                    </Code>
                  }
                />
                <Divider className="my-1" />
              </>
            ) : null}

            {docItem.fileName ? (
              <>
                <InfoItem
                  label={t('mediaInfo.fileName')}
                  value={docItem.fileName}
                />
                <Divider className="my-1" />
              </>
            ) : null}

            <InfoItem
              label={t('mediaInfo.format')}
              value={docItem.extension?.toUpperCase() ?? 'PDF'}
            />
            <Divider className="my-1" />

            {docItem.mimeType ? (
              <>
                <InfoItem
                  label={t('mediaInfo.mimeType')}
                  value={docItem.mimeType}
                />
                <Divider className="my-1" />
              </>
            ) : null}

            {docItem.sizeInBytes ? (
              <>
                <InfoItem
                  label={t('mediaInfo.size')}
                  value={formatBytes(docItem.sizeInBytes)}
                />
                <Divider className="my-1" />
              </>
            ) : null}

            {info ? (
              <div className="grid grid-cols-2 gap-4 mt-4">
                <div>
                  <InfoItem
                    label={t('documentInfo.pages')}
                    value={String(info.pageCount)}
                  />
                  <Divider className="!my-2" />
                </div>
                <div>
                  <InfoItem
                    label={t('documentInfo.pageSize')}
                    value={pageSizeDisplay}
                  />
                  <Divider className="!my-2" />
                </div>
                {info.imageCount > 0 ? (
                  <div>
                    <InfoItem
                      label={t('documentInfo.embeddedImages')}
                      value={String(info.imageCount)}
                    />
                    <Divider className="!my-2" />
                  </div>
                ) : null}
                {isPdfExtension(docItem.extension) ? (
                  <div>
                    <InfoItem
                      label={t('documentInfo.pdfVersion')}
                      value={info.pdfVersion ? `PDF ${info.pdfVersion}` : null}
                    />
                    <Divider className="!my-2" />
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>
        ) : loadingMetadata ? (
          <div className="flex justify-center py-8">
            <Spinner />
          </div>
        ) : metadataEntries.length > 0 ? (
          <div className="space-y-4">
            {metadataEntries.map(([key, value]) => (
              <div key={key}>
                <InfoItem label={startCase(key)} value={value} />
                <Divider className="my-2" />
              </div>
            ))}
          </div>
        ) : (
          <p className="text-sm text-zinc-500 dark:text-zinc-400 py-4">
            {t('mediaInfo.notAvailable')}
          </p>
        )}
      </ScrollShadow>
    </section>
  )
}

function InfoItem({ label, value }: { label: string; value: React.ReactNode }) {
  const { t } = useTranslation()
  return (
    <div className="flex items-baseline justify-between select-text">
      <span className="text-sm font-medium text-zinc-600 dark:text-zinc-400">
        {label}:
      </span>
      <span className="text-[13px] text-zinc-800 dark:text-zinc-200 ml-2 max-w-[75%] text-end">
        {value || t('mediaInfo.notAvailable')}
      </span>
    </div>
  )
}

export default DocumentInfo
