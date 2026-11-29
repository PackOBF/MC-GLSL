#version 150
// expect-link: varying-interpolation
in vec2 varyingValue;
out vec4 color;
void main(){ color=vec4(varyingValue,0,1); }
