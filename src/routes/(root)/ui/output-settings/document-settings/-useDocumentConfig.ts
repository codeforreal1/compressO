import { useSnapshot } from 'valtio'

import { appProxy, normalizeBatchMediaConfig } from '@/routes/(root)/-state'
import type { DocumentConfig } from '@/types/app'

export function useDocumentConfig(mediaIndex: number) {
  const {
    state: {
      media,
      commonConfigForBatchCompression,
      isCompressing,
      isProcessCompleted,
      isLoadingMediaFiles,
    },
  } = useSnapshot(appProxy)

  const documentItem =
    media.length > 0 &&
    mediaIndex >= 0 &&
    media[mediaIndex]?.type === 'document'
      ? media[mediaIndex]
      : null

  const config =
    documentItem?.config ?? commonConfigForBatchCompression.documentConfig

  const shouldDisableInput =
    media.length === 0 ||
    isCompressing ||
    isProcessCompleted ||
    isLoadingMediaFiles

  const updateConfig = (updater: (draft: DocumentConfig) => void) => {
    if (
      mediaIndex >= 0 &&
      appProxy.state.media[mediaIndex]?.type === 'document'
    ) {
      updater(appProxy.state.media[mediaIndex].config)
      appProxy.state.media[mediaIndex].isConfigDirty = true
    } else if (appProxy.state.media.length > 1) {
      updater(appProxy.state.commonConfigForBatchCompression.documentConfig)
      normalizeBatchMediaConfig()
    }
  }

  return {
    documentItem,
    config,
    shouldDisableInput,
    updateConfig,
  }
}
