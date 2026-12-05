import { SelectItem } from '@heroui/react'
import { open } from '@tauri-apps/plugin-dialog'
import { AnimatePresence, motion } from 'framer-motion'
import cloneDeep from 'lodash/cloneDeep'
import { useCallback } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { useSnapshot } from 'valtio'

import Button from '@/components/Button'
import Card from '@/components/Card'
import Icon from '@/components/Icon'
import Select from '@/components/Select'
import Slider from '@/components/Slider'
import Switch from '@/components/Switch'
import TextInput from '@/components/TextInput'
import type { VideoWatermarkConfig, WatermarkDynamicMode } from '@/types/app'
import { inputExtensions } from '@/types/compression'
import { slideDownTransition } from '@/utils/animation'
import { isCustomWatermarkBounds } from '@/utils/watermark'
import { appProxy, videoWatermarkConfigInitialState } from '../../-state'

const DYNAMIC_MODES: readonly WatermarkDynamicMode[] = [
  'randomJump',
  'bounce',
  'cornerHop',
  'pulse',
]

const STATIC_IMAGE_WATERMARK_EXTENSIONS = inputExtensions.image.filter(
  (ext) => ext !== 'gif',
)

type WatermarkSectionProps = {
  mediaIndex: number
  mediaType: 'video' | 'image'
}

function getTargetSlot(
  target: (typeof appProxy.state.media)[number] | undefined,
  mediaType: 'video' | 'image',
) {
  if (!target || target.type !== mediaType || !target.config) return null
  if (target.type === 'video') {
    return {
      isEnabled: Boolean(target.config.shouldWatermarkVideo),
      isEditMode: Boolean(target.config.isVideoWatermarkEditMode),
      config: target.config.watermarkVideoConfig ?? null,
      setEnabled: (val: boolean) => {
        target.config.shouldWatermarkVideo = val
      },
      setEditMode: (val: boolean) => {
        target.config.isVideoWatermarkEditMode = val
        if (val) {
          target.config.isVideoTrimEditMode = false
          target.config.isVideoTransformEditMode = false
        }
      },
      ensureConfig: (): VideoWatermarkConfig => {
        if (!target.config.watermarkVideoConfig) {
          target.config.watermarkVideoConfig = cloneDeep(
            videoWatermarkConfigInitialState,
          )
        }
        return target.config.watermarkVideoConfig
      },
    }
  }
  return {
    isEnabled: Boolean(target.config.shouldWatermarkImage),
    isEditMode: Boolean(target.config.isImageWatermarkEditMode),
    config: target.config.watermarkImageConfig ?? null,
    setEnabled: (val: boolean) => {
      target.config.shouldWatermarkImage = val
    },
    setEditMode: (val: boolean) => {
      target.config.isImageWatermarkEditMode = val
      if (val) {
        target.config.isImageTransformEditMode = false
      }
    },
    ensureConfig: (): VideoWatermarkConfig => {
      if (!target.config.watermarkImageConfig) {
        target.config.watermarkImageConfig = {
          ...cloneDeep(videoWatermarkConfigInitialState),
          isDynamic: false,
        }
      }
      return target.config.watermarkImageConfig
    },
  }
}

/** Shared watermark controls for video (static + dynamic) and image (static only). */
function WatermarkSection({ mediaIndex, mediaType }: WatermarkSectionProps) {
  const { t } = useTranslation()
  const supportsDynamic = mediaType === 'video'

  const {
    state: { media, isCompressing, isProcessCompleted, isLoadingMediaFiles },
  } = useSnapshot(appProxy)
  const item =
    mediaIndex >= 0 && media.length > 0 && media[mediaIndex]?.type === mediaType
      ? media[mediaIndex]
      : null
  const isEnabled =
    item?.type === 'video'
      ? item.config?.shouldWatermarkVideo
      : item?.type === 'image'
        ? item.config?.shouldWatermarkImage
        : false
  const isEditMode =
    item?.type === 'video'
      ? item.config?.isVideoWatermarkEditMode
      : item?.type === 'image'
        ? item.config?.isImageWatermarkEditMode
        : false
  const watermarkConfig =
    item?.type === 'video'
      ? item.config?.watermarkVideoConfig
      : item?.type === 'image'
        ? item.config?.watermarkImageConfig
        : null

  const watermarkImagePath = watermarkConfig?.imagePath ?? null
  const watermarkFileName = watermarkImagePath
    ? watermarkImagePath.split(/[/\\]/).pop()
    : null

  const getMutableSlot = useCallback(() => {
    if (mediaIndex < 0) return null
    const target = appProxy.state.media[mediaIndex]
    const slot = getTargetSlot(target, mediaType)
    return target && slot ? { target, slot } : null
  }, [mediaIndex, mediaType])

  const handleToggleChange = useCallback(
    (selected: boolean) => {
      const ctx = getMutableSlot()
      if (!ctx) return
      ctx.slot.setEnabled(selected)
      if (selected) {
        ctx.slot.ensureConfig()
        ctx.slot.setEditMode(true)
      } else {
        ctx.slot.setEditMode(false)
        if (
          ctx.target.type === 'video' &&
          ctx.target.config.watermarkVideoConfig
        ) {
          ctx.target.config.watermarkVideoConfig.timeRanges = undefined
          ctx.target.config.watermarkVideoConfig.dynamicBounds = null
        }
      }
      ctx.target.isConfigDirty = true
    },
    [getMutableSlot],
  )

  const handleWatermarkSelect = useCallback(async () => {
    try {
      const filePath = await open({
        directory: false,
        multiple: false,
        title: t('watermark.select'),
        filters: [
          {
            name: 'image',
            extensions: supportsDynamic
              ? inputExtensions.image
              : STATIC_IMAGE_WATERMARK_EXTENSIONS,
          },
        ],
      })
      if (typeof filePath === 'string') {
        const ctx = getMutableSlot()
        if (!ctx) return
        const wm = ctx.slot.ensureConfig()
        wm.imagePath = filePath
        ctx.slot.setEditMode(true)
        ctx.target.isConfigDirty = true
      }
    } catch (error: any) {
      toast.error(error?.message ?? t('watermark.selectFailed'))
    }
  }, [getMutableSlot, supportsDynamic, t])

  const handleClearWatermark = useCallback(() => {
    const ctx = getMutableSlot()
    if (!ctx || !ctx.slot.config) return
    ctx.slot.config.imagePath = null
    ctx.target.isConfigDirty = true
  }, [getMutableSlot])

  if (mediaIndex < 0) return null

  const shouldDisableInput =
    media.length === 0 ||
    isCompressing ||
    isProcessCompleted ||
    isLoadingMediaFiles

  const widthPercent = Math.round((watermarkConfig?.width ?? 0.2) * 100)
  const opacity = Math.round(watermarkConfig?.opacity ?? 100)
  const saturation = Math.round(watermarkConfig?.saturation ?? 100)
  const isDynamic = supportsDynamic && Boolean(watermarkConfig?.isDynamic)
  const dynamicMode: WatermarkDynamicMode =
    watermarkConfig?.dynamicMode ?? 'randomJump'
  const dynamicInterval = watermarkConfig?.dynamicInterval ?? 3
  const dynamicSpeed = watermarkConfig?.dynamicSpeed ?? 1
  const dynamicStartFromCenter = watermarkConfig?.dynamicStartFromCenter ?? true
  const hasCustomBoundary = isCustomWatermarkBounds(
    watermarkConfig?.dynamicBounds,
  )

  return (
    <div>
      <div className="w-full flex items-center">
        <Switch
          isSelected={Boolean(isEnabled)}
          onValueChange={handleToggleChange}
          isDisabled={shouldDisableInput}
        >
          <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
            {t('watermark.title')}
          </p>
        </Switch>
        {isEnabled ? (
          isEditMode ? (
            <Button
              size="sm"
              color="success"
              onPress={() => {
                const ctx = getMutableSlot()
                if (ctx) {
                  ctx.slot.setEditMode(false)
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
                const ctx = getMutableSlot()
                if (ctx) {
                  ctx.slot.setEditMode(true)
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

      <AnimatePresence initial={false}>
        {isEnabled && isEditMode ? (
          <motion.div {...slideDownTransition} className="pt-2">
            <Card className="px-3 py-3 shadow-none border-1 dark:border-none">
              <TextInput
                type="text"
                label=""
                placeholder={t('watermark.noneSelected')}
                value={watermarkFileName ?? t('watermark.noneSelected')}
                isDisabled={shouldDisableInput}
                isReadOnly
                classNames={{
                  input: 'text-xs',
                  mainWrapper: 'mb-3',
                }}
              />

              <div className="flex gap-2 mb-4">
                {!watermarkFileName ? (
                  <Button
                    type="button"
                    onPress={handleWatermarkSelect}
                    fullWidth
                    size="sm"
                    className="h-7 text-xs"
                    isDisabled={shouldDisableInput}
                  >
                    {t('watermark.choose')}
                    <Icon name="fileExplorer" size={14} />
                  </Button>
                ) : (
                  <>
                    <Button
                      type="button"
                      onPress={handleWatermarkSelect}
                      size="sm"
                      className="flex-1 h-7 text-xs"
                      isDisabled={shouldDisableInput}
                    >
                      {t('watermark.change')}
                      <Icon name="fileExplorer" size={14} />
                    </Button>
                    <Button
                      type="button"
                      onPress={handleClearWatermark}
                      size="sm"
                      className="flex-1 h-7 text-xs"
                      isDisabled={shouldDisableInput}
                      color="danger"
                    >
                      {t('queue.clear')}
                    </Button>
                  </>
                )}
              </div>

              <div className="space-y-6 pb-3">
                <Slider
                  label={t('watermark.size')}
                  minValue={5}
                  maxValue={100}
                  step={1}
                  value={widthPercent}
                  marks={[
                    { value: 5, label: '5%' },
                    { value: 50, label: '50%' },
                    { value: 100, label: '100%' },
                  ]}
                  getValue={(val) =>
                    `${Math.round(Array.isArray(val) ? val[0] : +val)}%`
                  }
                  onChange={(val) => {
                    if (Array.isArray(val)) return
                    const ctx = getMutableSlot()
                    if (!ctx) return
                    const nextWidth = Math.min(Math.max(val / 100, 0.05), 1)
                    const wm = ctx.slot.ensureConfig()
                    wm.width = nextWidth
                    wm.x = Math.min(wm.x, Math.max(0, 1 - nextWidth))
                    ctx.target.isConfigDirty = true
                  }}
                  isDisabled={shouldDisableInput}
                  classNames={{
                    label: 'text-xs text-gray-600 dark:text-gray-400',
                    mark: 'text-[11px] mt-2',
                    value: 'text-xs',
                  }}
                />

                <Slider
                  label={t('watermark.opacity')}
                  minValue={0}
                  maxValue={100}
                  step={1}
                  value={opacity}
                  marks={[
                    { value: 0, label: '0%' },
                    { value: 50, label: '50%' },
                    { value: 100, label: '100%' },
                  ]}
                  getValue={(val) =>
                    `${Math.round(Array.isArray(val) ? val[0] : +val)}%`
                  }
                  onChange={(val) => {
                    if (Array.isArray(val)) return
                    const ctx = getMutableSlot()
                    if (!ctx) return
                    const wm = ctx.slot.ensureConfig()
                    wm.opacity = val
                    ctx.target.isConfigDirty = true
                  }}
                  isDisabled={shouldDisableInput}
                  classNames={{
                    label: 'text-xs text-gray-600 dark:text-gray-400',
                    mark: 'text-[11px] mt-2',
                    value: 'text-xs',
                  }}
                />

                <Slider
                  label={t('watermark.saturation')}
                  minValue={0}
                  maxValue={200}
                  step={1}
                  value={saturation}
                  marks={[
                    { value: 0, label: t('watermark.bw') },
                    { value: 100, label: '100%' },
                    { value: 200, label: '200%' },
                  ]}
                  getValue={(val) =>
                    `${Math.round(Array.isArray(val) ? val[0] : +val)}%`
                  }
                  onChange={(val) => {
                    if (Array.isArray(val)) return
                    const ctx = getMutableSlot()
                    if (!ctx) return
                    const wm = ctx.slot.ensureConfig()
                    wm.saturation = val
                    ctx.target.isConfigDirty = true
                  }}
                  isDisabled={shouldDisableInput}
                  classNames={{
                    label: 'text-xs text-gray-600 dark:text-gray-400',
                    mark: 'text-[11px] mt-2',
                    value: 'text-xs',
                  }}
                />
              </div>

              {supportsDynamic ? (
                <div className="pt-3 mt-1 border-t border-default-200/60 dark:border-default-100/60">
                  <div className="flex items-center">
                    <Switch
                      size="xs"
                      isSelected={isDynamic}
                      onValueChange={(selected) => {
                        const ctx = getMutableSlot()
                        if (!ctx) return
                        const wm = ctx.slot.ensureConfig()
                        wm.isDynamic = selected
                        if (selected && !wm.dynamicMode) {
                          wm.dynamicMode = 'randomJump'
                        }
                        if (selected && wm.dynamicInterval == null) {
                          wm.dynamicInterval = 3
                        }
                        if (selected && wm.dynamicSpeed == null) {
                          wm.dynamicSpeed = 1
                        }
                        if (selected && wm.dynamicSeed == null) {
                          wm.dynamicSeed = 1
                        }
                        if (selected && wm.dynamicStartFromCenter == null) {
                          wm.dynamicStartFromCenter = true
                        }
                        ctx.target.isConfigDirty = true
                      }}
                      isDisabled={shouldDisableInput}
                    >
                      <span className="text-gray-600 dark:text-gray-400 text-xs">
                        {t('watermark.dynamicTitle')}
                      </span>
                    </Switch>
                  </div>

                  <AnimatePresence initial={false}>
                    {isDynamic ? (
                      <motion.div
                        {...slideDownTransition}
                        className="pt-3 space-y-5"
                      >
                        <Select
                          fullWidth
                          label={t('watermark.dynamicPattern')}
                          size="sm"
                          selectedKeys={[dynamicMode]}
                          disallowEmptySelection
                          onSelectionChange={(keys) => {
                            const [key] = [...keys]
                            if (!key) return
                            const ctx = getMutableSlot()
                            if (!ctx) return
                            const wm = ctx.slot.ensureConfig()
                            wm.dynamicMode = key as WatermarkDynamicMode
                            ctx.target.isConfigDirty = true
                          }}
                          isDisabled={shouldDisableInput}
                          classNames={{
                            label: '!text-gray-600 dark:!text-gray-400 text-xs',
                          }}
                        >
                          {DYNAMIC_MODES.map((modeKey) => (
                            <SelectItem
                              key={modeKey}
                              textValue={t(`watermark.patterns.${modeKey}`)}
                              description={t(
                                `watermark.patternDescriptions.${modeKey}`,
                              )}
                            >
                              {t(`watermark.patterns.${modeKey}`)}
                            </SelectItem>
                          ))}
                        </Select>

                        {dynamicMode === 'bounce' ? (
                          <Slider
                            label={t('watermark.dynamicSpeed')}
                            minValue={0.2}
                            maxValue={3}
                            step={0.1}
                            value={dynamicSpeed}
                            marks={[
                              { value: 0.2, label: '0.2x' },
                              { value: 1, label: '1x' },
                              { value: 3, label: '3x' },
                            ]}
                            getValue={(val) =>
                              `${(Array.isArray(val) ? val[0] : +val).toFixed(1)}x`
                            }
                            onChange={(val) => {
                              if (Array.isArray(val)) return
                              const ctx = getMutableSlot()
                              if (!ctx) return
                              const wm = ctx.slot.ensureConfig()
                              wm.dynamicSpeed = val
                              ctx.target.isConfigDirty = true
                            }}
                            isDisabled={shouldDisableInput}
                            classNames={{
                              label: 'text-xs text-gray-600 dark:text-gray-400',
                              mark: 'text-[11px] mt-2',
                              value: 'text-xs',
                            }}
                          />
                        ) : (
                          <Slider
                            label={t('watermark.dynamicInterval')}
                            minValue={1}
                            maxValue={30}
                            step={0.5}
                            value={dynamicInterval}
                            marks={[
                              { value: 1, label: '1s' },
                              { value: 15, label: '15s' },
                              { value: 30, label: '30s' },
                            ]}
                            getValue={(val) =>
                              `${Array.isArray(val) ? val[0] : +val}s`
                            }
                            onChange={(val) => {
                              if (Array.isArray(val)) return
                              const ctx = getMutableSlot()
                              if (!ctx) return
                              const wm = ctx.slot.ensureConfig()
                              wm.dynamicInterval = val
                              ctx.target.isConfigDirty = true
                            }}
                            isDisabled={shouldDisableInput}
                            classNames={{
                              label: 'text-xs text-gray-600 dark:text-gray-400',
                              mark: 'text-[11px] mt-2',
                              value: 'text-xs',
                            }}
                          />
                        )}

                        <Switch
                          size="xs"
                          isSelected={dynamicStartFromCenter}
                          onValueChange={(selected) => {
                            const ctx = getMutableSlot()
                            if (!ctx) return
                            const wm = ctx.slot.ensureConfig()
                            wm.dynamicStartFromCenter = selected
                            ctx.target.isConfigDirty = true
                          }}
                          isDisabled={shouldDisableInput}
                        >
                          <span className="text-gray-600 dark:text-gray-400 text-xs">
                            {t('watermark.startFromCenter')}
                          </span>
                        </Switch>

                        <p className="text-[11px] text-gray-500 dark:text-gray-400">
                          {t('watermark.dynamicBoundaryHint')}
                        </p>

                        <div className="flex flex-col gap-2">
                          <Button
                            type="button"
                            size="sm"
                            fullWidth
                            variant="flat"
                            className="h-7 text-xs"
                            isDisabled={shouldDisableInput}
                            onPress={() => {
                              const ctx = getMutableSlot()
                              if (!ctx) return
                              const wm = ctx.slot.ensureConfig()
                              const prevSeed = wm.dynamicSeed ?? 1
                              let nextSeed =
                                Math.floor(Math.random() * 10000) + 1
                              if (nextSeed === prevSeed) {
                                nextSeed = (nextSeed % 10000) + 1
                              }
                              wm.dynamicSeed = nextSeed
                              ctx.target.watermarkPreviewSeq =
                                (ctx.target.watermarkPreviewSeq ?? 0) + 1
                              ctx.target.isConfigDirty = true
                            }}
                          >
                            <Icon name="redo" size={14} />
                            {t('watermark.reroll')}
                          </Button>
                          {hasCustomBoundary ? (
                            <Button
                              type="button"
                              size="sm"
                              fullWidth
                              variant="light"
                              className="h-7 text-xs"
                              isDisabled={shouldDisableInput}
                              onPress={() => {
                                const ctx = getMutableSlot()
                                if (!ctx) return
                                const wm = ctx.slot.ensureConfig()
                                wm.dynamicBounds = null
                                ctx.target.isConfigDirty = true
                              }}
                            >
                              {t('watermark.resetBoundary')}
                            </Button>
                          ) : null}
                        </div>
                      </motion.div>
                    ) : null}
                  </AnimatePresence>
                </div>
              ) : null}
            </Card>
          </motion.div>
        ) : null}
      </AnimatePresence>
    </div>
  )
}

export default WatermarkSection
