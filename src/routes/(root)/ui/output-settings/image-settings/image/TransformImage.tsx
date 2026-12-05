import { core } from '@tauri-apps/api'
import { useTranslation } from 'react-i18next'
import { useSnapshot } from 'valtio'

import Button from '@/components/Button'
import Icon from '@/components/Icon'
import Switch from '@/components/Switch'
import { appProxy } from '@/routes/(root)/-state'

type TransformProps = {
  mediaIndex: number
}

function Transform({ mediaIndex }: TransformProps) {
  const { t } = useTranslation()
  const {
    state: { media, isCompressing, isProcessCompleted, isLoadingMediaFiles },
  } = useSnapshot(appProxy)
  if (mediaIndex < 0) return null

  const image =
    media.length > 0 && media[mediaIndex]?.type === 'image'
      ? media[mediaIndex]
      : null
  const { config } = image ?? {}
  const { shouldTransformImage, isImageTransformEditMode } = config ?? {}

  const shouldDisableInput =
    media.length === 0 ||
    isCompressing ||
    isProcessCompleted ||
    isLoadingMediaFiles

  return (
    <div className="w-full flex">
      <Switch
        isSelected={shouldTransformImage}
        onValueChange={() => {
          if (
            appProxy.state.media[mediaIndex].type === 'image' &&
            appProxy.state.media[mediaIndex]?.config
          ) {
            appProxy.state.media[mediaIndex].config.shouldTransformImage =
              !shouldTransformImage
            appProxy.state.media[mediaIndex].config.isImageTransformEditMode =
              !shouldTransformImage
            appProxy.state.media[mediaIndex].config.isImageWatermarkEditMode =
              false
            appProxy.state.media[mediaIndex].isConfigDirty = true

            if (shouldTransformImage) {
              const previewUrl =
                appProxy.state.media[mediaIndex].config.transformImageConfig
                  ?.previewUrl
              if (previewUrl) {
                URL.revokeObjectURL(previewUrl)
              }
              appProxy.state.media[mediaIndex].config.transformImageConfig =
                undefined
              appProxy.state.media[mediaIndex].thumbnailPath =
                core.convertFileSrc(
                  appProxy.state.media[mediaIndex].thumbnailPathRaw!,
                )
            }
          }
        }}
        isDisabled={shouldDisableInput}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('transform.title')}
        </p>
      </Switch>
      {shouldTransformImage ? (
        isImageTransformEditMode ? (
          <Button
            size="sm"
            color="success"
            onPress={() => {
              if (appProxy.state.media[mediaIndex].type === 'image') {
                appProxy.state.media[
                  mediaIndex
                ].config.isImageTransformEditMode = false
              }
            }}
            className="h-[unset] py-1 ml-auto"
            isDisabled={shouldDisableInput}
          >
            {t('common.save')}
          </Button>
        ) : (
          <Button
            size="sm"
            onPress={() => {
              if (appProxy.state.media[mediaIndex].type === 'image') {
                appProxy.state.media[
                  mediaIndex
                ].config.isImageTransformEditMode = true
                appProxy.state.media[
                  mediaIndex
                ].config.isImageWatermarkEditMode = false
              }
            }}
            className="h-[unset] py-1 ml-auto"
            isDisabled={shouldDisableInput}
          >
            <Icon name="pencil" size={16} /> {t('common.edit')}
          </Button>
        )
      ) : null}
    </div>
  )
}

export default Transform
