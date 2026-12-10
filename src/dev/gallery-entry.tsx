import ReactDOM from 'react-dom/client'
import '../global.css'

import ButtonGallery from './ButtonGallery'

const rootElement = document.getElementById('app')!
ReactDOM.createRoot(rootElement).render(<ButtonGallery />)
