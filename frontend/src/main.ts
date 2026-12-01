import { mount } from 'svelte'
import Shell from './Shell.svelte'
import './style.css'

mount(Shell, { target: document.getElementById('app')! })
