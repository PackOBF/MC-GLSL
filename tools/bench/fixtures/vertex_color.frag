#version 100
precision mediump float;
uniform vec4 ColorModulator;
varying vec4 vertexColor;

void main() {
    vec4 tintedColor = vertexColor * ColorModulator;
    gl_FragColor = tintedColor;
}
