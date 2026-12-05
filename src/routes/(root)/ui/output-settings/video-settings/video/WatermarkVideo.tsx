import WatermarkSection from '@/routes/(root)/ui/output-settings/WatermarkSection'

type WatermarkVideoProps = {
  mediaIndex: number
}

function WatermarkVideo({ mediaIndex }: WatermarkVideoProps) {
  return <WatermarkSection mediaIndex={mediaIndex} mediaType="video" />
}

export default WatermarkVideo
