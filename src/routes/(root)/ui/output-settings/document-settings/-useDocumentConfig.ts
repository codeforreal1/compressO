import { useSnapshot } from 'valtio'

import { appProxy, normalizeBatchMediaConfig } from '@/routes/(root)/-state'
import type { DocumentConfig } from '@/types/app'
import { isPdfExtension } from '@/types/compression'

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

  // Merge PDFs takes whole PDFs: a split page file cannot be merged, so merge wins over split
  const isMergeBatch =
    media.length >= 2 &&
    media.every((m) => m.type === 'document' && isPdfExtension(m.extension)) &&
    Boolean(commonConfigForBatchCompression.documentConfig.mergePdfs)

  return {
    documentItem,
    config,
    shouldDisableInput,
    updateConfig,
    isMergeBatch,
  }
}
