import { Divider, Tab } from '@heroui/react'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import Tabs from '@/components/Tabs'
import CompressionQuality from './document/CompressionQuality'
import DocumentExtension from './document/Extension'
import Grayscale from './document/Grayscale'
import ImageDpi from './document/ImageDpi'
import MergePdfs from './document/MergePdfs'
import PageSelection from './document/PageSelection'
import Others from './others/-index'
import PresetSelector from '../PresetSelector'

type DocumentSettingsProps = {
  mediaIndex: number
}

const TABS = {
  document: { id: 'document' },
  others: { id: 'others' },
} as const

function DocumentSettings({ mediaIndex }: DocumentSettingsProps) {
  const { t } = useTranslation()
  const [tab, setTab] = useState<keyof typeof TABS>('document')

  return (
    <section>
      <PresetSelector mediaType="document" mediaIndex={mediaIndex} />
      <Tabs
        aria-label={t('outputSettings.compressionSettings')}
        size="sm"
        selectedKey={tab}
        onSelectionChange={(key) => setTab(key as keyof typeof TABS)}
        className="w-full"
        fullWidth
        classNames={{
          tab: 'h-6',
          tabContent: 'text-[11px]',
        }}
      >
        {Object.values(TABS).map((item) => (
          <Tab
            key={item.id}
            value={item.id}
            title={t(`outputSettings.tabs.${item.id}`)}
          />
        ))}
      </Tabs>
      <div className="my-4">
        {tab === 'document' ? (
          <div>
            <div>
              <CompressionQuality mediaIndex={mediaIndex} />
              <Divider className="my-3" />
            </div>
            <div className="!mt-10">
              <ImageDpi mediaIndex={mediaIndex} />
              <Divider className="my-3" />
            </div>
            <div>
              <Grayscale mediaIndex={mediaIndex} />
              <Divider className="my-3" />
            </div>
            <div>
              <PageSelection mediaIndex={mediaIndex} />
              <MergePdfs mediaIndex={mediaIndex} />
            </div>
            <div className="!mt-10">
              <DocumentExtension mediaIndex={mediaIndex} />
            </div>
          </div>
        ) : (
          <Others mediaIndex={mediaIndex} />
        )}
      </div>
    </section>
  )
}

export default DocumentSettings
