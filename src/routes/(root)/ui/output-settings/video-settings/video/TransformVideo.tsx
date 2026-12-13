import { core } from '@tauri-apps/api'
import { useTranslation } from 'react-i18next'
import { useSnapshot } from 'valtio'

import Button from '@/components/Button'
import Icon from '@/components/Icon'
import Switch from '@/components/Switch'
import { appProxy } from '../../../../-state'

type TransformVideoProps = {
  mediaIndex: number
}

function TransformVideo({ mediaIndex }: TransformVideoProps) {
  const { t } = useTranslation()

  const {
    state: { media, isCompressing, isProcessCompleted, isLoadingMediaFiles },
  } = useSnapshot(appProxy)
  if (mediaIndex < 0) return null

  const video =
    media.length > 0 && media[mediaIndex]?.type === 'video'
      ? media[mediaIndex]
      : null
  const { config } = video ?? {}
  const { shouldTransformVideo, isVideoTransformEditMode } = config ?? {}

  const shouldDisableInput =
    media.length === 0 ||
    isCompressing ||
    isProcessCompleted ||
    isLoadingMediaFiles

  return (
    <div className="w-full flex">
      <Switch
        isSelected={shouldTransformVideo}
        onValueChange={() => {
          if (
            appProxy.state.media[mediaIndex].type === 'video' &&
            appProxy.state.media[mediaIndex]?.config
          ) {
            appProxy.state.media[mediaIndex].config.shouldTransformVideo =
              !shouldTransformVideo
            appProxy.state.media[mediaIndex].config.isVideoTransformEditMode =
              !shouldTransformVideo
            appProxy.state.media[mediaIndex].config.isVideoTrimEditMode = false
            appProxy.state.media[mediaIndex].config.isVideoWatermarkEditMode =
              false
            appProxy.state.media[mediaIndex].isConfigDirty = true

            if (shouldTransformVideo) {
              const previewUrl =
                appProxy.state.media[mediaIndex].config.transformVideoConfig
                  ?.previewUrl
              if (previewUrl) {
                URL.revokeObjectURL(previewUrl)
              }
              appProxy.state.media[mediaIndex].config.transformVideoConfig =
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
      {shouldTransformVideo ? (
        isVideoTransformEditMode ? (
          <Button
            size="sm"
            color="success"
            onPress={() => {
              if (appProxy.state.media[mediaIndex].type === 'video') {
                appProxy.state.media[
                  mediaIndex
                ].config.isVideoTransformEditMode = false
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
              if (appProxy.state.media[mediaIndex].type === 'video') {
                appProxy.state.media[
                  mediaIndex
                ].config.isVideoTransformEditMode = true
                appProxy.state.media[mediaIndex].config.isVideoTrimEditMode =
                  false
                appProxy.state.media[
                  mediaIndex
                ].config.isVideoWatermarkEditMode = false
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

export default TransformVideo
