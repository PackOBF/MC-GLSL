#version 430
layout(location=0) out vec4 o;
layout(location=0) in vec3 v;
void main(){ o=vec4(v.x>0.?v.y:v.z); }
