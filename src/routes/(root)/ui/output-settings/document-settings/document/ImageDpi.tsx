import { SelectItem } from '@heroui/react'
import { useTranslation } from 'react-i18next'

import Select from '@/components/Select'
import { useDocumentConfig } from '../-useDocumentConfig'

type ImageDpiProps = {
  mediaIndex: number
}

const DPI_OPTIONS = [
  { key: 'original', value: null },
  { key: 'printer', value: 300 },
  { key: 'ebook', value: 150 },
  { key: 'screen', value: 72 },
] as const

function ImageDpi({ mediaIndex }: ImageDpiProps) {
  const { t } = useTranslation()
  const { config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  const selectedKey =
    config.imageDpi != null ? String(config.imageDpi) : 'original'

  return (
    <Select
      fullWidth
      label={t('documentSettings.imageDpi.label')}
      selectedKeys={[selectedKey]}
      onChange={(evt) => {
        const raw = evt.target.value
        if (!raw) return
        const nextDpi = raw === 'original' ? null : Number(raw)
        updateConfig((draft) => {
          draft.imageDpi = Number.isFinite(nextDpi) ? nextDpi : null
        })
      }}
      className="w-full"
      classNames={{
        label: '!text-gray-600 dark:!text-gray-400 text-sm',
      }}
      isDisabled={shouldDisableInput || Boolean(config.shouldUseTargetSize)}
    >
      {DPI_OPTIONS.map((option) => (
        <SelectItem
          key={option.value != null ? String(option.value) : 'original'}
        >
          {t(`documentSettings.imageDpi.options.${option.key}`)}
        </SelectItem>
      ))}
    </Select>
  )
}

export default ImageDpi
