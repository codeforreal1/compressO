import type { MediaTab } from '@/types/app'

/** A media as the filter tabs see it (audio files are videos without a picture) */
export type TabbedMedia = {
  type: 'video' | 'image' | 'document'
  isAudioFile?: boolean
}

/** The tab a media is shown in ("Videos" leaves out audio files) */
export function mediaTabOf(media: TabbedMedia): Exclude<MediaTab, 'all'> {
  if (media.type === 'video') {
    return media.isAudioFile ? 'audio' : 'videos'
  }
  if (media.type === 'image') {
    return 'images'
  }
  return 'documents'
}

/** Whether a media is shown with this filter tab */
export function isMediaInTab(media: TabbedMedia, tab: MediaTab): boolean {
  return tab === 'all' || mediaTabOf(media) === tab
}

/** The tabs with media in them, in the tab bar's order */
export function presentMediaTabs(
  media: readonly TabbedMedia[],
): Exclude<MediaTab, 'all'>[] {
  const present = new Set(media.map(mediaTabOf))
  const order: Exclude<MediaTab, 'all'>[] = [
    'videos',
    'images',
    'audio',
    'documents',
  ]
  return order.filter((tab) => present.has(tab))
}
