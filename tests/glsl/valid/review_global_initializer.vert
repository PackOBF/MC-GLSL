#version 450
#extension GL_EXT_shader_non_constant_global_initializers : enable
int globalValue=1;
int unusedValue=++globalValue;
void main(){gl_Position=vec4(globalValue);}
