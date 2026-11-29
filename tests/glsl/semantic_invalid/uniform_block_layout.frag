#version 150
// expect-link: uniform-block-layout
layout(packed) uniform U { float value; };
out vec4 color;
void main(){ color=vec4(value); }
