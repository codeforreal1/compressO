import WatermarkSection from '@/routes/(root)/ui/output-settings/WatermarkSection'

type WatermarkImageProps = {
  mediaIndex: number
}

function WatermarkImage({ mediaIndex }: WatermarkImageProps) {
  return <WatermarkSection mediaIndex={mediaIndex} mediaType="image" />
}

export default WatermarkImage
