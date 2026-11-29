import { ScrollShadow, Tab } from '@heroui/react'
import { AnimatePresence, motion } from 'framer-motion'
import React from 'react'
import { useTranslation } from 'react-i18next'
import { useSnapshot } from 'valtio'

import Layout from '@/components/Layout'
import Tabs from '@/components/Tabs'
import Title from '@/components/Title'
import type { MediaTab } from '@/types/app'
import { zoomInTransition } from '@/utils/animation'
import { cn } from '@/utils/tailwind'
import CompressionActions from './CompressionActions'
import CompressionProgress from './CompressionProgress'
import CustomizeMediaOnBatchActions from './CustomizeMediaOnBatchActions'
import ExitMedia from './ExitMedia'
import ExportContractButton from './ExportContractButton'
import OutputSettings from './output-settings/-index'
import PreviewBatchMedia from './PreviewBatchMedia'
import PreviewClips from './PreviewClips'
import PreviewDocumentPages from './PreviewDocumentPages'
import PreviewSingleVideo from './PreviewSingleMedia'
import StartCompression from './StartCompression'
import styles from './styles.module.css'
import { appProxy } from '../-state'

function MediaConfig() {
  const { t } = useTranslation()
  const {
    state: {
      activeTab,
      media,
      isCompressing,
      isProcessCompleted,
      isLoadingMediaFiles,
      selectedMediaIndexForCustomization,
      isPreviewingClip,
    },
  } = useSnapshot(appProxy)

  const singleFile = media.length === 1 ? media[0] : null
  const showsClips =
    singleFile?.type === 'video' &&
    isProcessCompleted &&
    (singleFile.compressedFile?.clips?.length ?? 0) > 0
  const showsDocumentPages =
    singleFile?.type === 'document' &&
    isProcessCompleted &&
    (singleFile.compressedFile?.pageOutputs?.length ?? 0) > 1

  return (
    <Layout
      containerProps={{ className: 'relative' }}
      childrenProps={{
        className: 'h-full',
      }}
    >
      <div
        className={cn([
          'h-full p-6',
          isPreviewingClip
            ? 'grid grid-cols-1 gap-4'
            : styles.videoConfigContainer,
        ])}
      >
        <section
          className={cn(
            'relative min-w-0 w-full h-full px-4 py-6 rounded-xl border-2 border-zinc-200 dark:border-zinc-800',
          )}
        >
          {media.length > 1 && selectedMediaIndexForCustomization === -1 ? (
            <motion.div
              className="flex justify-center absolute left-1/2 top-[-16px]"
              {...zoomInTransition}
            >
              <Tabs
                aria-label={t('mediaConfig.filter')}
                size="sm"
                selectedKey={activeTab}
                onSelectionChange={(t) => {
                  appProxy.state.activeTab = t as MediaTab
                }}
                className="mb-4"
                classNames={{
                  base: 'dark:bg-zinc-900 rounded-xl',
                  tabContent: 'text-[11px]',
                  tab: 'h-5',
                }}
              >
                <Tab key="all" value="all" title={t('mediaConfig.all')} />
                <Tab
                  key="videos"
                  value="videos"
                  title={t('batch.label_videos')}
                />
                <Tab
                  key="images"
                  value="images"
                  title={t('batch.label_images')}
                />
                <Tab key="audio" value="audio" title={t('batch.label_audio')} />
                <Tab
                  key="documents"
                  value="documents"
                  title={t('batch.label_documents')}
                />
              </Tabs>
            </motion.div>
          ) : null}
          {/* A single media has its exit in the preview's header */}
          {media.length > 1 &&
          selectedMediaIndexForCustomization === -1 &&
          !isCompressing &&
          !isLoadingMediaFiles ? (
            <motion.div
              className="absolute left-4 top-[-16px] z-[1] rounded-full bg-white1 dark:bg-black1"
              {...zoomInTransition}
            >
              <ExitMedia />
            </motion.div>
          ) : null}
          <AnimatePresence>
            {media.length > 1 ? (
              <>
                <PreviewBatchMedia />
                {selectedMediaIndexForCustomization > -1 ? (
                  <CustomizeMediaOnBatchActions />
                ) : null}
              </>
            ) : showsClips ? (
              <PreviewClips mediaIndex={0} />
            ) : showsDocumentPages ? (
              <PreviewDocumentPages mediaIndex={0} />
            ) : (
              <PreviewSingleVideo mediaIndex={0} />
            )}
          </AnimatePresence>
        </section>
        {!isPreviewingClip ? (
          <section className="relative p-4 w-full h-full rounded-xl border-2 border-zinc-200 dark:border-zinc-800">
            <div className="flex items-center justify-between w-full mb-2">
              <Title
                title={
                  media.length === 1 || selectedMediaIndexForCustomization > -1
                    ? t('mediaConfig.outputSettings')
                    : t('mediaConfig.batchSettings')
                }
                className="text-xl font-bold"
              />
              {!isCompressing ? (
                <div className="flex items-center gap-1">
                  <ExportContractButton />
                  <CompressionActions />
                </div>
              ) : null}
            </div>
            <ScrollShadow className="h-[78vh] hxl:h-[82vh] pb-10" hideScrollBar>
              <OutputSettings
                mediaIndex={
                  media.length === 1 ? 0 : selectedMediaIndexForCustomization
                }
              />
            </ScrollShadow>
            <div className="absolute bottom-4 left-4 right-4">
              <StartCompression />
            </div>
          </section>
        ) : null}
      </div>
      {isCompressing ? <CompressionProgress /> : null}
    </Layout>
  )
}

export default React.memo(MediaConfig)
